//! `HideCursor` (implements `DuringGame`): while a game runs on top of Plasma, KWin hides a mouse
//! cursor that does not move, with its own `hidecursor` effect (D-Bus `org.kde.KWin /Effects`).
//! The cursor stays where it is and comes back when it moves. Must leave the effect alone if the
//! user enabled it, and leave no trace in KWin's settings.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use lico_core::model::Game;

use crate::dedicated::Runner;
use crate::during_game::DuringGame;
use crate::kwin_script;

const EFFECT: &str = "hidecursor";
const SCRIPT_NAME: &str = "lico-cursor";
/// The effect's delay in `kwinrc`. KWin's default (0) hides the cursor only while typing.
const DELAY_KEY: [&str; 6] = [
    "--file",
    "kwinrc",
    "--group",
    "Effect-hidecursor",
    "--key",
    "InactivityDuration",
];

/// Unloads the effect if lico's windows are gone (crash), after `const pid = …;`. The delay
/// covers a window that lico hides and shows again.
const SCRIPT: &str = "const list = () => workspace.windowList ? workspace.windowList() : workspace.clientList();
const timer = new QTimer();
timer.singleShot = true;
timer.interval = 2000;
timer.timeout.connect(() => {
    if (!list().some(w => w.pid === pid)) {
        callDBus('org.kde.KWin', '/Effects', 'org.kde.kwin.Effects', 'unloadEffect', 'hidecursor');
    }
});
(workspace.windowRemoved || workspace.clientRemoved).connect(w => { if (w.pid === pid) { timer.start(); } });
";

/// Loads the effect before each game and unloads it afterwards.
pub struct HideCursor {
    runner: Box<dyn Runner>,
    /// Folder for the script file (the user's runtime dir).
    dir: PathBuf,
    /// lico's process id: the effect goes away with its windows.
    pid: u32,
    /// Seconds without a move before the cursor is hidden.
    delay_s: u64,
    /// The effect was loaded here, not by the user.
    loaded: AtomicBool,
}

impl HideCursor {
    pub fn new(runner: Box<dyn Runner>, dir: PathBuf, pid: u32, delay_s: u64) -> Self {
        Self {
            runner,
            dir,
            pid,
            delay_s,
            loaded: AtomicBool::new(false),
        }
    }

    /// Calls `method` of KWin's effects for the cursor effect.
    fn effect(&self, method: &str) -> Option<String> {
        let method = format!("org.kde.kwin.Effects.{method}");
        let mut args = vec!["call", "--session", "--dest", "org.kde.KWin"];
        args.extend(["--object-path", "/Effects", "--method", &method, EFFECT]);
        self.runner.output("gdbus", &args)
    }

    /// Gives the loaded effect its delay. The setting is written only for the time KWin reads
    /// it; a delay chosen by the user is kept.
    fn set_delay(&self) -> Result<(), String> {
        let own = self.runner.output("kreadconfig6", &DELAY_KEY);
        if own.is_some_and(|v| !v.trim().is_empty()) {
            return Ok(());
        }
        let delay = self.delay_s.to_string();
        let mut write = DELAY_KEY.to_vec();
        write.push(&delay);
        self.runner.run("kwriteconfig6", &write)?;
        let read = self.effect("reconfigureEffect");
        let mut delete = DELAY_KEY.to_vec();
        delete.extend(["--delete", ""]);
        self.runner.run("kwriteconfig6", &delete)?;
        read.map(|_| ())
            .ok_or_else(|| "KWin did not read the delay".into())
    }
}

impl DuringGame for HideCursor {
    fn start(&self, _: &Game) {
        match self.effect("loadEffect") {
            Some(answer) if answer.contains("true") => self.loaded.store(true, Ordering::Relaxed),
            // Already loaded: by the user, or by a game that failed to start (`loaded` is set).
            Some(_) => return,
            None => {
                tracing::warn!("KWin cannot hide the mouse cursor");
                return;
            }
        }
        let script = format!("const pid = {};\n{SCRIPT}", self.pid);
        if let Err(err) = self
            .set_delay()
            .and_then(|()| kwin_script::load(self.runner.as_ref(), &self.dir, SCRIPT_NAME, &script))
        {
            tracing::warn!(err, "the mouse cursor may stay visible");
        }
    }

    fn stop(&self) {
        if self.loaded.swap(false, Ordering::Relaxed) {
            kwin_script::unload(self.runner.as_ref(), SCRIPT_NAME);
            self.effect("unloadEffect");
        }
    }
}

#[cfg(test)]
#[path = "cursor_tests.rs"]
mod tests;
