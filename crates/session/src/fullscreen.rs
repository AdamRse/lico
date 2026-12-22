//! `KeepFullscreen` (implements `GameHooks`): while a game runs on top of Plasma, a KWin script
//! puts the game's window back to fullscreen whenever it is not (a panel stays visible
//! otherwise). KWin tells it about changes: nothing runs in lico. Must not touch windows that
//! were open before the game.

use std::path::PathBuf;

use lico_core::model::Game;
use lico_core::services::GameHooks;

use crate::kwin_script;
use crate::sddm::Runner;

const NAME: &str = "lico-fullscreen";

/// Loads the script before each game and unloads it afterwards.
pub struct KeepFullscreen {
    pub runner: Box<dyn Runner>,
    /// Folder for the script file (the user's runtime dir).
    pub dir: PathBuf,
    /// lico's process id: its window is left alone, and without it the script does nothing.
    pub pid: u32,
}

/// Rules, after `const pid = …;`. The delay lets a starting game finish its own changes. The
/// number of tries is limited so that a game refusing fullscreen is not fought forever. Windows
/// under a third of the screen are launchers or messages, and Steam's own windows are not games.
const SCRIPT: &str = "const maxTries = 20, delay = 500;
const notGames = ['steam', 'steamwebhelper'];
const list = () => workspace.windowList ? workspace.windowList() : workspace.clientList();
function isGame(w) {
    if (w.pid === pid || !w.normalWindow || w.transient || !w.fullScreenable) { return false; }
    if (notGames.includes(String(w.resourceClass).toLowerCase())) { return false; }
    const screen = w.output ? w.output.geometry : workspace.virtualScreenGeometry;
    return w.frameGeometry.width * 3 >= screen.width && w.frameGeometry.height * 3 >= screen.height;
}
function watch(w) {
    if (!w.normalWindow || w.pid === pid) { return; }
    let tries = 0;
    const timer = new QTimer();
    timer.singleShot = true;
    timer.interval = delay;
    timer.timeout.connect(() => {
        const all = list();
        if (w.fullScreen || tries >= maxTries || !all.includes(w) || !all.some(o => o.pid === pid)) { return; }
        if (isGame(w)) { tries += 1; w.fullScreen = true; }
    });
    const later = () => { if (!w.fullScreen) { timer.start(); } };
    w.fullScreenChanged.connect(later);
    w.frameGeometryChanged.connect(later);
    later();
}
(workspace.windowAdded || workspace.clientAdded).connect(watch);
";

impl KeepFullscreen {
    /// The whole script.
    pub fn script(&self) -> String {
        format!("const pid = {};\n{SCRIPT}", self.pid)
    }

    /// Unloads the script (game over, or console mode left during a game).
    pub fn stop(&self) {
        kwin_script::unload(self.runner.as_ref(), NAME);
    }
}

impl GameHooks for KeepFullscreen {
    fn before_launch(&self, _: &Game) {
        if let Err(err) = kwin_script::load(self.runner.as_ref(), &self.dir, NAME, &self.script()) {
            tracing::warn!(err, "the game may not stay fullscreen");
        }
    }

    fn after_end(&self, _: &Game) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::SourceId;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Calls(Arc<Mutex<Vec<String>>>);

    impl Runner for Calls {
        fn run(&self, _: &str, args: &[&str]) -> Result<(), String> {
            self.0.lock().unwrap().push(args[7..].join(" "));
            Ok(())
        }
    }

    #[test]
    fn script_lives_as_long_as_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Calls::default();
        let keep = KeepFullscreen {
            runner: Box::new(calls.clone()),
            dir: dir.path().into(),
            pid: 4242,
        };
        assert!(keep.script().starts_with("const pid = 4242;\n"));
        let game = Game::new(SourceId::NATIVE, "g", "G");
        keep.before_launch(&game);
        let file = dir.path().join("lico-fullscreen.js");
        let method = |m: &str| format!("org.kde.kwin.Scripting.{m}");
        let mut expected = vec![
            method("unloadScript lico-fullscreen"),
            method(&format!("loadScript {} lico-fullscreen", file.display())),
            method("start"),
        ];
        assert_eq!(*calls.0.lock().unwrap(), expected);
        assert!(!file.exists());
        keep.after_end(&game);
        expected.push(method("unloadScript lico-fullscreen"));
        assert_eq!(*calls.0.lock().unwrap(), expected);
    }
}
