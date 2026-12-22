//! `SteamLauncher`: asks Steam to run a game (`steam -silent steam://rungameid/<id>`, store
//! window not shown) and follows the game itself, not the `steam` call: it looks for Steam's
//! `reaper` of the app (every `poll_interval`, only while starting, up to `start_timeout`),
//! then blocks on its end; a game already running is followed without asking Steam again.
//! Quit = SIGTERM/SIGKILL to the reaper and its descendants.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lico_core::model::{Game, LaunchSpec, SourceId};
use lico_core::services::{
    ExitStatus, Launcher, ProcessControl, ProcessRunner, RunningProcess, Sourced,
};
use lico_core::{CoreError, CoreResult};

use super::procs::ProcessTable;

/// Usual delay between two looks for a starting game (a `/proc` scan, about 1 ms).
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Launches Steam games.
pub struct SteamLauncher {
    pub runner: Arc<dyn ProcessRunner>,
    pub procs: Arc<dyn ProcessTable>,
    /// Program and first arguments starting Steam (`["steam"]`, or a Flatpak command).
    pub command: Vec<String>,
    /// Time Steam gets to start the game (it may have to start itself, update, compile shaders).
    pub start_timeout: Duration,
    /// Delay between two looks for the game while it starts.
    pub poll_interval: Duration,
}

impl Sourced for SteamLauncher {
    fn source(&self) -> SourceId {
        SourceId::STEAM
    }
}

impl Launcher for SteamLauncher {
    fn launch(&self, game: &Game) -> CoreResult<Box<dyn RunningProcess>> {
        let spec = launch_spec(game, &self.command)?;
        let shared = Arc::new(Shared::default());
        // Already running (lico restarted, or started from Steam): follow it. Asking Steam
        // again would queue a second launch that starts as soon as this one ends.
        if let Some(pid) = self.procs.find_app(&game.external_id) {
            tracing::info!(appid = game.external_id, pid, "Steam game already running");
            *shared.phase() = Phase::Running(pid);
        } else {
            self.start_steam(&spec)?;
        }
        Ok(Box::new(SteamGame {
            appid: game.external_id.clone(),
            procs: Arc::clone(&self.procs),
            control: Arc::new(SteamControl {
                shared,
                procs: Arc::clone(&self.procs),
            }),
            start_timeout: self.start_timeout,
            poll_interval: self.poll_interval,
        }))
    }
}

impl SteamLauncher {
    /// Runs the `steam` call (fails at once if Steam cannot be started at all).
    fn start_steam(&self, spec: &LaunchSpec) -> CoreResult<()> {
        let mut client = self.runner.spawn(spec)?;
        // The `steam` call ends at once when Steam already runs; otherwise it *is* Steam and
        // lives on. Either way it must be waited for (no zombie), never stopped by "quit game".
        let reaped = std::thread::Builder::new()
            .name("lico-steam-client".into())
            .spawn(move || {
                if let Err(err) = client.wait() {
                    tracing::debug!(%err, "steam client wait failed");
                }
            });
        if let Err(err) = reaped {
            tracing::warn!(%err, "the steam client will not be reaped");
        }
        Ok(())
    }
}

/// The `steam` call for `game`. Pure.
pub fn launch_spec(game: &Game, command: &[String]) -> CoreResult<LaunchSpec> {
    let unsupported = |reason: &str| CoreError::Unsupported {
        game: game.id.to_string(),
        reason: reason.into(),
    };
    if game.source != SourceId::STEAM {
        return Err(unsupported("not a Steam game"));
    }
    let appid = game.external_id.as_str();
    if appid.is_empty() || !appid.bytes().all(|b| b.is_ascii_digit()) {
        return Err(unsupported("the Steam app id is not a number"));
    }
    let (program, first_args) = command
        .split_first()
        .ok_or_else(|| unsupported("no Steam command configured"))?;
    let mut spec = LaunchSpec::new(program.as_str());
    spec.args.extend(first_args.iter().cloned());
    Ok(spec
        .arg("-silent")
        .arg(format!("steam://rungameid/{appid}")))
}

/// Where the game is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Starting,
    Running(u32),
    /// "Quit game" before the game appeared: stop waiting for it.
    Cancelled,
}

#[derive(Default)]
struct Shared {
    phase: Mutex<Phase>,
    changed: Condvar,
}

impl Shared {
    fn phase(&self) -> MutexGuard<'_, Phase> {
        self.phase.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A Steam game being started or played.
struct SteamGame {
    appid: String,
    procs: Arc<dyn ProcessTable>,
    control: Arc<SteamControl>,
    start_timeout: Duration,
    poll_interval: Duration,
}

impl SteamGame {
    /// Waits until the game's reaper shows up; `None` if cancelled.
    fn wait_start(&self) -> CoreResult<Option<u32>> {
        let shared = &self.control.shared;
        let deadline = Instant::now() + self.start_timeout;
        let mut phase = shared.phase();
        loop {
            match *phase {
                Phase::Cancelled => return Ok(None),
                Phase::Running(pid) => return Ok(Some(pid)),
                Phase::Starting => {}
            }
            if let Some(pid) = self.procs.find_app(&self.appid) {
                *phase = Phase::Running(pid);
                tracing::info!(appid = self.appid, pid, "Steam game started");
                return Ok(Some(pid));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(CoreError::backend(
                    "Steam did not start the game",
                    format!(
                        "app {} not seen within {:?}",
                        self.appid, self.start_timeout
                    ),
                ));
            }
            // Woken early by "quit game".
            phase = shared
                .changed
                .wait_timeout(phase, self.poll_interval.min(left))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl RunningProcess for SteamGame {
    fn pid(&self) -> Option<u32> {
        match *self.control.shared.phase() {
            Phase::Running(pid) => Some(pid),
            _ => None,
        }
    }

    fn wait_started(&mut self) -> CoreResult<()> {
        self.wait_start().map(|_| ())
    }

    fn wait(&mut self) -> CoreResult<ExitStatus> {
        if let Some(pid) = self.wait_start()? {
            self.procs.wait_exit(pid)?;
        }
        // Steam does not tell the game's exit code.
        Ok(ExitStatus { code: None })
    }

    fn control(&self) -> Arc<dyn ProcessControl> {
        self.control.clone()
    }
}

/// Stops a Steam game.
struct SteamControl {
    shared: Arc<Shared>,
    procs: Arc<dyn ProcessTable>,
}

impl SteamControl {
    fn stop(&self, kill: bool) -> CoreResult<()> {
        let mut phase = self.shared.phase();
        match *phase {
            Phase::Running(pid) => self.procs.signal_tree(pid, kill),
            Phase::Starting => {
                tracing::warn!("quit before Steam started the game: no longer waiting for it");
                *phase = Phase::Cancelled;
                self.shared.changed.notify_all();
                Ok(())
            }
            Phase::Cancelled => Ok(()),
        }
    }
}

impl ProcessControl for SteamControl {
    fn terminate(&self) -> CoreResult<()> {
        self.stop(false)
    }

    fn kill(&self) -> CoreResult<()> {
        self.stop(true)
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
