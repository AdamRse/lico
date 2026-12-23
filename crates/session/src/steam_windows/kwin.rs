//! `HideSteam` (implements `DuringGame`): while a Steam game starts and runs on top of Plasma, a
//! KWin script hides the Steam windows that only show progress (its own start, "Launching…",
//! notifications) and puts the others, which wait for an answer, over lico's loading screen.
//! The rules are in KWin; the same ones for gamescope are in `x11`.

use std::path::PathBuf;

use lico_core::model::{Game, SourceId};

use super::{LAUNCHING, SPLASH_NAME, SPLASH_TITLE};
use crate::dedicated::Runner;
use crate::during_game::DuringGame;
use crate::kwin_script;

const NAME: &str = "lico-steam";

/// Rules, after the constants of `script`. Hidden = transparent at once (nothing flashes),
/// then minimized, which gives the focus back to lico; opaque again a second later, so that the
/// window is normal if someone opens it from the task bar.
const SCRIPT: &str = "let starting = true;
const isSteam = w => ['steam', 'steamwebhelper'].includes(String(w.resourceClass).toLowerCase());
const isSplash = w => String(w.resourceName) === splashName && w.caption === splashTitle;
// KWin adds ' <2>' to a title already in use; some titles have a no-break space.
const title = w => w.caption.replace(/\\u00a0/g, ' ').replace(/ <\\d+>$/, '');
// A popup against the right side of the screen, unlike the menus of a question.
const isNotification = w => w.utility && w.output
    && w.frameGeometry.x + w.frameGeometry.width === w.output.geometry.x + w.output.geometry.width;
const isProgress = w => isSplash(w) || titles.includes(title(w));
function hide(w) {
    w.opacity = 0;
    w.minimized = true;
    const timer = new QTimer();
    timer.singleShot = true;
    timer.interval = 1000;
    timer.timeout.connect(() => { if (w.minimized) { w.opacity = 1; } });
    timer.start();
}
function added(w) {
    if (!w.managed) {
        if (isSteam(w) && isNotification(w)) { w.opacity = 0; }
        return;
    }
    if (w.pid === pid) { return; }
    if (!isSteam(w)) {
        if (w.normalWindow) { starting = false; }
        return;
    }
    let tries = 0;
    const place = () => {
        if (isProgress(w)) {
            if (!w.minimized && tries < 5) { tries += 1; hide(w); }
        } else if (starting && w.caption !== '' && !w.minimized) {
            workspace.activeWindow = w;
        }
    };
    w.captionChanged.connect(place);
    w.minimizedChanged.connect(() => { if (isProgress(w)) { place(); } });
    place();
}
if (workspace.windowAdded) { workspace.windowAdded.connect(added); }
";

/// Loads the script before each Steam game and unloads it afterwards.
pub struct HideSteam {
    pub runner: Box<dyn Runner>,
    /// Folder for the script file (the user's runtime dir).
    pub dir: PathBuf,
    /// lico's process id: its window is not the game's.
    pub pid: u32,
}

impl HideSteam {
    /// The whole script.
    fn script(&self) -> String {
        let titles: Vec<String> = LAUNCHING.iter().map(|t| format!("'{t}'")).collect();
        format!(
            "const pid = {}, titles = [{}];
const splashName = '{SPLASH_NAME}', splashTitle = '{SPLASH_TITLE}';
{SCRIPT}",
            self.pid,
            titles.join(", ")
        )
    }
}

impl DuringGame for HideSteam {
    fn start(&self, game: &Game) {
        if game.source != SourceId::STEAM {
            return;
        }
        if let Err(err) = kwin_script::load(self.runner.as_ref(), &self.dir, NAME, &self.script()) {
            tracing::warn!(err, "Steam's windows may show while the game starts");
        }
    }

    fn stop(&self) {
        kwin_script::unload(self.runner.as_ref(), NAME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Calls(Arc<Mutex<Vec<String>>>);

    impl Runner for Calls {
        fn run(&self, _: &str, args: &[&str]) -> Result<(), String> {
            let method = args[7].rsplit('.').next().unwrap();
            self.0.lock().unwrap().push(method.to_owned());
            Ok(())
        }
    }

    #[test]
    fn only_steam_games_load_the_script() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Calls::default();
        let hide = HideSteam {
            runner: Box::new(calls.clone()),
            dir: dir.path().into(),
            pid: 4242,
        };
        hide.start(&Game::new(SourceId::NATIVE, "g", "G"));
        assert!(calls.0.lock().unwrap().is_empty());
        hide.start(&Game::new(SourceId::STEAM, "239350", "Spelunky"));
        let loaded = ["unloadScript", "loadScript", "start"];
        assert_eq!(*calls.0.lock().unwrap(), loaded);
    }

    #[test]
    fn titles_are_a_javascript_list() {
        let hide = HideSteam {
            runner: Box::new(Calls::default()),
            dir: PathBuf::new(),
            pid: 4242,
        };
        let script = hide.script();
        assert!(script.starts_with("const pid = 4242, titles = ['Launching...', 'Lancement…', "));
        assert!(LAUNCHING.iter().all(|t| !t.contains(['\'', '\\'])));
    }
}
