//! `KwinStacking` (implements `WindowStacking`): in fallback mode on Plasma, KWin's focus stealing
//! prevention keeps lico's re-shown window below a running game, so lico asks KWin itself through
//! a tiny KWin script (D-Bus `org.kde.KWin /Scripting`, run with `gdbus`). The only KDE-specific
//! code of lico: used only for the Guide menu over a game, never for switching modes.

use std::path::PathBuf;

use lico_core::services::WindowStacking;
use lico_core::{CoreError, CoreResult};

use crate::env::Environment;
use crate::sddm::{Runner, SystemRunner};

const GDBUS: &str = "gdbus";

/// Raises/lowers the window of process `pid` with KWin scripts written to `dir`.
pub struct KwinStacking {
    pub runner: Box<dyn Runner>,
    /// Folder for the script files (the user's runtime dir).
    pub dir: PathBuf,
    /// lico's process id (its window is found by pid).
    pub pid: u32,
}

/// Window list and activation, for Plasma 6 (`windowList`/`activeWindow`) and 5 (`clientList`/`activeClient`).
const PRELUDE: &str = "const list = workspace.windowList ? workspace.windowList() : workspace.clientList();
const stack = workspace.stackingOrder || list;
function activate(w) {
    w.minimized = false;
    if ('activeWindow' in workspace) { workspace.activeWindow = w; } else { workspace.activeClient = w; }
}
";

impl KwinStacking {
    /// KWin help when lico runs on top of a Plasma session (not inside its own gamescope session).
    pub fn for_environment(env: &Environment, dir: Option<PathBuf>, pid: u32) -> Option<Self> {
        let plasma = env
            .desktop
            .as_deref()
            .is_some_and(|d| d.split(':').any(|part| part == "kde"));
        (plasma && !env.in_lico_session() && !env.gamescope).then_some(Self {
            runner: Box::new(SystemRunner),
            dir: dir?,
            pid,
        })
    }

    /// Script activating lico's own window.
    pub fn raise_script(&self) -> String {
        format!(
            "{PRELUDE}const pid = {};\nfor (const w of list) {{ if (w.pid === pid && w.normalWindow) {{ activate(w); }} }}\n",
            self.pid
        )
    }

    /// Script activating the window under lico: the topmost fullscreen one that is not lico (the
    /// game, even if Steam raised its own window meanwhile), else the topmost normal one.
    pub fn lower_script(&self) -> String {
        format!(
            "{PRELUDE}const pid = {};
const others = stack.filter(w => w.pid !== pid && w.normalWindow && !w.skipTaskbar);
const full = others.filter(w => w.fullScreen);
const target = full.length ? full[full.length - 1] : others[others.length - 1];
if (target) {{ activate(target); }}
",
            self.pid
        )
    }

    /// Loads, starts and unloads `script` under `name`.
    fn run_script(&self, name: &str, script: &str) -> CoreResult<()> {
        let file = self.dir.join(format!("{name}.js"));
        std::fs::write(&file, script).map_err(|e| {
            CoreError::backend(
                format!("cannot write the KWin script {}", file.display()),
                e,
            )
        })?;
        let file_arg = file.to_string_lossy().into_owned();
        let call = |method: &str, args: &[&str]| -> CoreResult<()> {
            let mut all = vec![
                "call",
                "--session",
                "--dest",
                "org.kde.KWin",
                "--object-path",
                "/Scripting",
                "--method",
                method,
            ];
            all.extend_from_slice(args);
            self.runner
                .run(GDBUS, &all)
                .map_err(|e| CoreError::backend(format!("KWin script call {method} failed"), e))
        };
        // A script left loaded by a crash would block loading it again under the same name.
        let _ = call("org.kde.kwin.Scripting.unloadScript", &[name]);
        let result = call("org.kde.kwin.Scripting.loadScript", &[&file_arg, name])
            .and_then(|()| call("org.kde.kwin.Scripting.start", &[]));
        let _ = call("org.kde.kwin.Scripting.unloadScript", &[name]);
        let _ = std::fs::remove_file(&file);
        result
    }
}

impl WindowStacking for KwinStacking {
    fn name(&self) -> &str {
        "kwin"
    }

    fn raise(&self) -> CoreResult<()> {
        self.run_script("lico-raise", &self.raise_script())
    }

    fn lower(&self) -> CoreResult<()> {
        self.run_script("lico-lower", &self.lower_script())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Calls(Arc<Mutex<Vec<String>>>);

    impl Runner for Calls {
        fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
            let method = args.get(7).copied().unwrap_or_default();
            self.0.lock().unwrap().push(format!("{program} {method}"));
            Ok(())
        }
    }

    #[test]
    fn only_on_plasma_outside_the_lico_session() {
        let env = |desktop: &str| Environment {
            desktop: Some(desktop.into()),
            ..Default::default()
        };
        let dir = || Some(PathBuf::from("/run/user/1000"));
        assert!(KwinStacking::for_environment(&env("kde"), dir(), 1).is_some());
        assert!(KwinStacking::for_environment(&env("kde"), None, 1).is_none());
        assert!(KwinStacking::for_environment(&env("gnome"), dir(), 1).is_none());
        assert!(KwinStacking::for_environment(&env("lico"), dir(), 1).is_none());
        let nested = Environment {
            gamescope: true,
            ..env("kde")
        };
        assert!(KwinStacking::for_environment(&nested, dir(), 1).is_none());
    }

    #[test]
    fn raise_loads_starts_and_unloads_a_script() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Calls::default();
        let kwin = KwinStacking {
            runner: Box::new(calls.clone()),
            dir: dir.path().into(),
            pid: 4242,
        };
        kwin.raise().unwrap();
        let calls = calls.0.lock().unwrap().clone();
        assert_eq!(
            calls,
            [
                "gdbus org.kde.kwin.Scripting.unloadScript",
                "gdbus org.kde.kwin.Scripting.loadScript",
                "gdbus org.kde.kwin.Scripting.start",
                "gdbus org.kde.kwin.Scripting.unloadScript",
            ]
        );
        // The script file is removed afterwards.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(kwin.raise_script().contains("const pid = 4242;"));
        assert!(kwin.lower_script().contains("w.pid !== pid"));
        assert!(kwin.lower_script().contains("w.fullScreen"));
    }
}
