//! `DesktopSetup` (implements `SetupControl`): switches screens and sound to the console setup
//! and puts the desktop's back. The desktop's state is saved to a file first and the file is
//! removed only once restored, so any later lico can finish an interrupted restore. `Active` =
//! a setup in use, restored when dropped, with a `Guard` process in case lico crashes.
//! Screens need Plasma (`kscreen-doctor`); in the dedicated session gamescope drives the screen
//! and only the sound is changed.

mod edid;
mod guard;
mod placement;
pub mod screens;
mod sound;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use lico_core::model::setup::{ConsoleSetup, DetectedSetup, Screen, ScreenTarget, SoundChoice};
use lico_core::services::SetupControl;
use lico_core::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};

use crate::dedicated::Runner;
pub use guard::{Guard, wait_parent};
use screens::SavedScreen;
use sound::{Card, SavedSound, ScreenSound, Sink};

/// Checks after a change: a TV takes a few seconds to announce its sound.
const STEP: Duration = Duration::from_millis(250);
/// Pauses between the calls of a screen change, as checked on a real TV (see `screens::steps`).
const SETTLE: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];
const SCREEN_STEPS: u32 = 12;
const SOUND_STEPS: u32 = 60;
const RESTORE_STEPS: u32 = 12;
/// The sound server switches the card by itself at first; forced only after this many steps
/// (a forced profile is remembered by the server).
const PATIENCE: u32 = 4;
/// How long `test` shows the setup.
const TEST_TIME: Duration = Duration::from_secs(10);

/// Model of the screen on a plug (`DP-3` → `LG TV`), from the kernel.
pub fn screen_model(connector: &str) -> Option<String> {
    edid::model(Path::new(edid::DRM), connector)
}

/// The desktop's state, as saved to the file.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Snapshot {
    /// Empty when lico does not drive the screens (dedicated session).
    screens: Vec<SavedScreen>,
    sound: SavedSound,
}

/// Applies and restores setups.
pub struct DesktopSetup {
    pub runner: Box<dyn Runner>,
    /// Where the desktop's state is kept while the console setup is in use.
    pub file: PathBuf,
    /// Plasma runs: screens can be changed.
    pub screens: bool,
    /// lico's own binary, started as the guard; `None` = no guard (tests).
    pub guard: Option<String>,
    /// Folder for the KWin script.
    pub runtime_dir: Option<PathBuf>,
    /// Model of the screen on a plug.
    pub model: fn(&str) -> Option<String>,
    /// Waits between checks (instant in tests).
    pub sleep: fn(Duration),
}

fn failed(what: &str, why: impl Into<String>) -> CoreError {
    CoreError::backend(what.to_owned(), std::io::Error::other(why.into()))
}

impl DesktopSetup {
    fn read_screens(&self) -> CoreResult<(String, Vec<Screen>)> {
        let json = self
            .runner
            .output(screens::PROGRAM, &["-j"])
            .ok_or_else(|| failed("cannot read the screens", "kscreen-doctor failed"))?;
        let list = screens::parse(&json, self.model).ok_or_else(|| {
            failed(
                "cannot read the screens",
                "unexpected kscreen-doctor output",
            )
        })?;
        Ok((json, list))
    }

    fn list<T: serde::de::DeserializeOwned>(&self, what: &str) -> Option<Vec<T>> {
        sound::parse(&self.runner.output("pactl", &["-f", "json", "list", what])?)
    }

    fn cards(&self) -> Vec<Card> {
        self.list("cards").unwrap_or_default()
    }

    fn sinks(&self) -> Vec<Sink> {
        self.list("sinks").unwrap_or_default()
    }

    fn pactl(&self, args: &[&str]) -> bool {
        match self.runner.run("pactl", args) {
            Ok(()) => true,
            Err(err) => {
                tracing::warn!(?args, err, "pactl failed");
                false
            }
        }
    }

    fn default_sink(&self) -> Option<String> {
        let key = ["-n", "default", "0", "default.configured.audio.sink"];
        self.runner
            .output("pw-metadata", &key)
            .and_then(|text| sound::configured_default(&text))
            .or_else(|| self.runner.output("pactl", &["get-default-sink"]))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    /// Saves the desktop's state, then changes the screens; the sound follows with
    /// `apply_sound`. On failure the desktop is put back and nothing stays changed.
    pub fn enter(&self, setup: &ConsoleSetup) -> CoreResult<()> {
        let (json, now) = if self.screens {
            self.read_screens()?
        } else {
            Default::default()
        };
        let targets = if self.screens {
            Some(setup.layout(&now).ok_or_else(|| {
                failed(
                    "the console screen is not plugged in",
                    setup.main_screen.clone(),
                )
            })?)
        } else {
            None
        };
        // A state left by an interrupted restore is still the desktop's: never overwrite it.
        if !self.file.exists() {
            self.save(&now)?;
        }
        if let Some(targets) = targets
            && let Err(err) = self.apply_screens(&json, &now, &targets)
        {
            if let Err(undo) = self.restore() {
                tracing::error!(%undo, "cannot put the desktop back");
            }
            return Err(err);
        }
        if self.screens
            && setup.screens.iter().any(|s| *s != setup.main_screen)
            && let Some(dir) = &self.runtime_dir
            && let Err(err) = placement::start(self.runner.as_ref(), dir, &setup.main_screen)
        {
            tracing::warn!(err, "windows may open on another screen");
        }
        Ok(())
    }

    fn save(&self, now: &[Screen]) -> CoreResult<()> {
        let snapshot = Snapshot {
            screens: now.iter().map(SavedScreen::from).collect(),
            sound: SavedSound::new(self.default_sink(), &self.cards(), &self.sinks()),
        };
        let what = "cannot remember the desktop setup";
        let text =
            serde_json::to_string_pretty(&snapshot).map_err(|e| CoreError::backend(what, e))?;
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| CoreError::backend(what, e))?;
        }
        // Renamed into place: a half-written state could not be restored.
        let part = self.file.with_extension("part");
        std::fs::write(&part, text)
            .and_then(|()| std::fs::rename(&part, &self.file))
            .map_err(|e| CoreError::backend(what, e))
    }

    fn apply_screens(
        &self,
        json: &str,
        now: &[Screen],
        targets: &[ScreenTarget],
    ) -> CoreResult<()> {
        for (i, step) in screens::steps(json, now, targets).iter().enumerate() {
            if let Some(pause) = i.checked_sub(1).and_then(|i| SETTLE.get(i)) {
                (self.sleep)(*pause);
            }
            self.apply_step(step)?;
        }
        Ok(())
    }

    fn apply_step(&self, step: &screens::Step) -> CoreResult<()> {
        let args: Vec<&str> = step.args.iter().map(String::as_str).collect();
        tracing::info!(?args, "changing the screens");
        self.runner
            .run(screens::PROGRAM, &args)
            .map_err(|e| failed("cannot change the screens", e))?;
        // kscreen-doctor ends well even when the change is refused.
        for _ in 0..SCREEN_STEPS {
            if screens::applied(&self.read_screens()?.1, &step.on) {
                return Ok(());
            }
            (self.sleep)(STEP);
        }
        Err(failed(
            "cannot change the screens",
            "the desktop refused the change",
        ))
    }

    /// Sends the sound where `setup` says. Waits for a screen just turned on (a few seconds):
    /// call it from a worker thread. Gives up when `cancel` is set.
    pub fn apply_sound(&self, setup: &ConsoleSetup, cancel: &AtomicBool) {
        let sink = match &setup.sound {
            SoundChoice::Keep => self.default_sink(),
            SoundChoice::Screen(connector) => self.wait_screen_sound(connector, cancel),
            SoundChoice::Output(id) => self.sinks().into_iter().map(|s| s.name).find(|n| n == id),
        };
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let Some(sink) = sink else {
            tracing::warn!(sound = %setup.sound, "console sound output not found, sound unchanged");
            return;
        };
        if setup.sound != SoundChoice::Keep {
            self.pactl(&["set-default-sink", &sink]);
        }
        if setup.full_volume {
            self.pactl(&["set-sink-mute", &sink, "0"]);
            self.pactl(&["set-sink-volume", &sink, "100%"]);
        }
        tracing::info!(sink, full_volume = setup.full_volume, "console sound");
    }

    fn wait_screen_sound(&self, connector: &str, cancel: &AtomicBool) -> Option<String> {
        let model = (self.model)(connector)?;
        let mut profile_steps = 0;
        for _ in 0..SOUND_STEPS {
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            match sound::of_screen(&model, &self.cards(), &self.sinks()) {
                ScreenSound::Ready(sink) => return Some(sink),
                ScreenSound::Profile { card, profile } => {
                    profile_steps += 1;
                    if profile_steps % PATIENCE == 0 {
                        self.pactl(&["set-card-profile", &card, &profile]);
                    }
                }
                ScreenSound::Missing => {}
            }
            (self.sleep)(STEP);
        }
        None
    }

    /// Puts back the desktop's screens and sound if a console setup was applied, else does
    /// nothing. The saved state is kept when the screens could not be put back.
    pub fn restore(&self) -> CoreResult<()> {
        let what = "cannot read the saved desktop setup";
        let text = match std::fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(CoreError::backend(what, e)),
        };
        let saved: Snapshot = match serde_json::from_str(&text) {
            Ok(saved) => saved,
            Err(e) => {
                // Unusable: keeping it would block saving the next one.
                let _ = std::fs::remove_file(&self.file);
                return Err(CoreError::backend(what, e));
            }
        };
        if !saved.screens.is_empty() {
            placement::stop(self.runner.as_ref());
            let (json, now) = self.read_screens()?;
            match screens::saved_targets(&saved.screens, &now) {
                Some(targets) => self.apply_screens(&json, &now, &targets)?,
                None => tracing::warn!("the desktop's screens are gone, screens unchanged"),
            }
        }
        self.restore_sound(&saved.sound, !saved.screens.is_empty());
        std::fs::remove_file(&self.file).map_err(|e| CoreError::backend(what, e))?;
        tracing::info!("desktop screens and sound restored");
        Ok(())
    }

    /// `cards`: also wait for the cards to be back on their profile (the screens are back on).
    fn restore_sound(&self, saved: &SavedSound, cards: bool) {
        if cards {
            for step in 1..=RESTORE_STEPS {
                let changed = saved.changed_profiles(&self.cards());
                if changed.is_empty() {
                    break;
                }
                if step == PATIENCE {
                    for (card, profile) in &changed {
                        self.pactl(&["set-card-profile", card, profile]);
                    }
                }
                (self.sleep)(STEP);
            }
        }
        let sinks = self.sinks();
        if let Some(sink) = &saved.default_sink {
            if sinks.iter().any(|s| s.name == *sink) {
                self.pactl(&["set-default-sink", sink]);
            } else {
                // Not there yet (its screen comes back with the desktop): remembered as the
                // choice, used as soon as it appears.
                let value = serde_json::json!({ "name": sink }).to_string();
                let key = "default.configured.audio.sink";
                let args = ["-n", "default", "0", key, &value, "Spa:String:JSON"];
                if let Err(err) = self.runner.run("pw-metadata", &args) {
                    tracing::warn!(err, sink, "cannot put the sound output back");
                }
            }
        }
        for command in saved.volume_commands(&sinks) {
            self.pactl(&command.iter().map(String::as_str).collect::<Vec<_>>());
        }
    }
}

impl SetupControl for DesktopSetup {
    fn detect(&self) -> CoreResult<DetectedSetup> {
        let mut screens = self.read_screens()?.1;
        screens.sort_by_key(|s| (!s.enabled, s.x));
        Ok(DetectedSetup {
            screens,
            sounds: sound::outputs(&self.sinks()),
        })
    }

    fn test(&self, setup: &ConsoleSetup) -> CoreResult<()> {
        let guard = self.start_guard();
        let entered = self.enter(setup);
        if entered.is_ok() {
            self.apply_sound(setup, &AtomicBool::new(false));
            (self.sleep)(TEST_TIME);
        }
        self.leave(guard)?;
        entered
    }
}

impl DesktopSetup {
    fn start_guard(&self) -> Option<Guard> {
        let program = self.guard.as_ref()?;
        Guard::start(program)
            .inspect_err(
                |err| tracing::warn!(%err, "no guard: a crash would keep the console setup"),
            )
            .ok()
    }

    /// Restores through the guard, or here if it could not.
    fn leave(&self, guard: Option<Guard>) -> CoreResult<()> {
        if guard.is_some_and(Guard::finish) {
            return Ok(());
        }
        self.restore()
    }
}

/// What must be ended before the desktop is put back.
struct Running {
    guard: Option<Guard>,
    sound: JoinHandle<()>,
}

/// The console setup in use; leaving (or dropping it) puts the desktop back.
pub struct Active {
    setup: Arc<DesktopSetup>,
    cancel: Arc<AtomicBool>,
    running: Mutex<Option<Running>>,
}

impl Active {
    /// Applies `wanted`: the screens now, the sound on a short thread (it may take seconds).
    pub fn start(setup: Arc<DesktopSetup>, wanted: ConsoleSetup) -> CoreResult<Self> {
        // First: from here on, a crash restores the desktop.
        let guard = setup.start_guard();
        if let Err(err) = setup.enter(&wanted) {
            setup.leave(guard)?;
            return Err(err);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (worker, stop) = (Arc::clone(&setup), Arc::clone(&cancel));
        let sound = std::thread::Builder::new()
            .name("lico-sound".into())
            .spawn(move || worker.apply_sound(&wanted, &stop))
            .map_err(|e| CoreError::backend("cannot start the sound thread", e))?;
        Ok(Self {
            setup,
            cancel,
            running: Mutex::new(Some(Running { guard, sound })),
        })
    }

    /// Puts the desktop back and waits for it; later calls do nothing.
    pub fn leave(&self) {
        let running = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let Some(Running { guard, sound }) = running else {
            return;
        };
        // The sound thread must not change the output after it was put back.
        self.cancel.store(true, Ordering::SeqCst);
        let _ = sound.join();
        if let Err(err) = self.setup.leave(guard) {
            tracing::error!(%err, "cannot put the desktop's screens and sound back");
        }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.leave();
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
