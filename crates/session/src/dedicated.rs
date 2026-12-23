//! `DedicatedBackend` (implements `SessionBackend`): console mode as a dedicated Wayland session
//! ("lico": gamescope + lico) opened by the login screen (`manager`). Entering it: remember the
//! desktop session, have the root helper (pkexec) prepare a one-shot autologin into lico, then ask
//! the desktop to log out (`desktops`). Never `loginctl terminate-session` (D045). Leaving it:
//! lico quits; the session script has the desktop session opened again (D036, D068).

use std::path::{Path, PathBuf};
use std::process::Command;

use lico_core::model::Mode;
use lico_core::model::setup::ConsoleSetup;
use lico_core::services::SessionBackend;
use lico_core::{CoreError, CoreResult};

use crate::env::Environment;
use crate::manager::{self, Manager};
use crate::{desktops, main_screen, setup};

/// Runs the commands of a switch (mocked in tests).
pub trait Runner: Send + Sync {
    /// Runs `program args`; `Err` carries its error output.
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String>;

    /// Standard output of `program args`, `None` if it failed.
    fn output(&self, _program: &str, _args: &[&str]) -> Option<String> {
        None
    }
}

/// `Runner` on the real system.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        let out = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
        }
    }

    fn output(&self, program: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(program).args(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// Where the installed pieces are.
#[derive(Debug, Clone)]
pub struct DedicatedFiles {
    /// Candidate paths of `lico-session-helper`, first existing one wins.
    pub helpers: Vec<PathBuf>,
    /// Folders where the `lico.desktop` session may be installed.
    pub session_dirs: Vec<PathBuf>,
    /// File remembering the desktop session to go back to, then the display manager (read by the
    /// session script).
    pub return_session: PathBuf,
    /// File naming the screen for gamescope, and its mode on a second line when the user chose
    /// the console's screens (read by the session script).
    pub console_screen: PathBuf,
    /// Folders of the desktop sessions to come back to.
    pub desktop_dirs: Vec<PathBuf>,
    /// Root of the system's settings (`/`) and of the kernel's screens.
    pub root: PathBuf,
}

impl DedicatedFiles {
    /// Usual locations: next to the binary (`<prefix>/lib/lico`), then `/usr/lib/lico`.
    pub fn standard(exe: Option<&Path>, data_dir: &Path) -> Self {
        let mut helpers: Vec<PathBuf> = exe
            .and_then(|e| {
                e.parent()?
                    .parent()
                    .map(|p| p.join("lib/lico/lico-session-helper"))
            })
            .into_iter()
            .collect();
        helpers.push(PathBuf::from("/usr/lib/lico/lico-session-helper"));
        Self {
            helpers,
            session_dirs: vec![
                PathBuf::from("/usr/share/wayland-sessions"),
                PathBuf::from("/usr/local/share/wayland-sessions"),
            ],
            return_session: data_dir.join("return-session"),
            console_screen: data_dir.join("console-screen"),
            desktop_dirs: [
                "/usr/share/wayland-sessions",
                "/usr/local/share/wayland-sessions",
                "/usr/share/xsessions",
            ]
            .map(PathBuf::from)
            .to_vec(),
            root: PathBuf::from("/"),
        }
    }

    fn helper(&self) -> Option<&Path> {
        self.helpers
            .iter()
            .map(PathBuf::as_path)
            .find(|p| p.is_file())
    }

    fn session_installed(&self) -> bool {
        self.session_dirs
            .iter()
            .any(|d| d.join("lico.desktop").is_file())
    }
}

/// Dedicated session through the display manager of this PC.
pub struct DedicatedBackend {
    pub env: Environment,
    pub files: DedicatedFiles,
    /// Programs needed (`pkexec`, `gamescope`, `loginctl`) are found in these folders.
    pub path: Vec<PathBuf>,
    pub runner: Box<dyn Runner>,
    /// The user's console setup, read at switch time (the settings may just have changed it).
    pub setup: Box<dyn Fn() -> ConsoleSetup + Send + Sync>,
    /// The screens are driven by NVIDIA's own driver (`nvidia_loaded`).
    pub nvidia: bool,
}

/// Whether NVIDIA's own driver drives screens on this PC.
pub fn nvidia_loaded() -> bool {
    Path::new("/sys/module/nvidia_drm").exists()
}

/// Programs a switch needs.
const PROGRAMS: [&str; 4] = ["pkexec", "gamescope", "loginctl", "systemd-run"];

/// SDDM: the logout may be cancelled (an application asks to save): after this delay, if the
/// desktop session is still there, the prepared autologin is removed. Elsewhere the helper
/// prepares nothing before the session has ended.
const CANCEL_CHECK: &str = "--on-active=120";
const CANCEL_SCRIPT: &str = r#"case "$(loginctl show-session "$1" -p State --value 2>/dev/null)" in active|online) exec pkexec "$2" cancel ;; esac"#;

impl DedicatedBackend {
    fn has_program(&self, name: &str) -> bool {
        self.path.iter().any(|d| d.join(name).is_file())
    }

    /// Why the backend cannot be used now (`None` = it can), for logs.
    pub fn missing(&self) -> Option<String> {
        self.not_installed().or_else(|| {
            self.black_screen().map(|screen| {
                format!(
                    "gamescope would leave {screen} black (NVIDIA, not the desktop's main screen)"
                )
            })
        })
    }

    /// Screen of the console that gamescope would leave black: with NVIDIA's driver, one that
    /// is not the desktop's main screen (D056). Reads the screens, so the answer may change.
    pub fn black_screen(&self) -> Option<String> {
        if !self.nvidia || self.env.in_lico_session() || !(self.setup)().enabled {
            return None;
        }
        let (program, args) = main_screen::SCREENS;
        let json = self.runner.output(program, args)?;
        let chosen = self.chosen_screen(&json)?;
        let chosen = chosen.lines().next()?;
        (main_screen::main_screen(&json)? != chosen).then(|| chosen.to_owned())
    }

    /// What this PC lacks for the dedicated session, whatever the screens.
    pub fn not_installed(&self) -> Option<String> {
        let Some(manager) = self.manager() else {
            return Some(format!(
                "lico does not know the login screen of this PC ({})",
                self.env.display_manager.as_deref().unwrap_or("none")
            ));
        };
        if self.files.helper().is_none() || !self.files.session_installed() {
            return Some(
                "the lico session is not installed (use the .deb or install.sh as root)".into(),
            );
        }
        let missing = |program: &str| {
            (!self.has_program(program)).then(|| format!("{program} is not installed"))
        };
        if let Some(why) = PROGRAMS.iter().find_map(|p| missing(p)) {
            return Some(why);
        }
        if self.env.in_lico_session() {
            return None;
        }
        let Some(desktop) = desktops::find(&self.env) else {
            return Some(format!(
                "lico does not know how to close this desktop ({})",
                self.env.desktop.as_deref().unwrap_or("unknown")
            ));
        };
        match self.return_session() {
            None => return Some("the session file of this desktop was not found".into()),
            // greetd has no X server of its own.
            Some((name, true)) if manager == Manager::Greetd => {
                return Some(format!("greetd cannot open the X11 session {name} again"));
            }
            Some(_) => {}
        }
        let groups = || self.runner.output("id", &["-nG"]);
        desktop
            .logout
            .iter()
            .find_map(|(program, _)| missing(program))
            .or_else(|| manager.obstacle(&self.files.root, groups))
    }

    fn manager(&self) -> Option<Manager> {
        Manager::from_service(self.env.display_manager.as_deref()?)
    }

    /// Session file of the desktop to come back to, and whether it is an X11 one.
    fn return_session(&self) -> Option<(String, bool)> {
        let names: Vec<&str> = self.env.desktop_names().collect();
        let named = self.env.session_name.as_deref();
        manager::return_session(&self.files.desktop_dirs, named, &names)
    }
}

impl DedicatedBackend {
    /// Writes the screen of the console for the session script: the one chosen in the settings,
    /// else the main screen of the desktop. Left alone, gamescope may pick a screen the user has
    /// turned off, and the preferred mode of a TV (often 4K at 24 Hz).
    fn remember_screen(&self) {
        let (program, args) = main_screen::SCREENS;
        let json = self.runner.output(program, args);
        let screen = json
            .as_deref()
            .and_then(|json| {
                self.chosen_screen(json)
                    .or_else(|| main_screen::main_screen(json))
            })
            .or_else(|| {
                let drm = main_screen::DRM.trim_start_matches('/');
                main_screen::find(self.runner.as_ref(), &self.files.root.join(drm))
            });
        let file = &self.files.console_screen;
        let done = match &screen {
            Some(name) => std::fs::write(file, format!("{name}\n")),
            None => match std::fs::remove_file(file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        };
        match done {
            Ok(()) => tracing::info!(?screen, "console screen"),
            Err(err) => tracing::warn!(%err, "cannot remember the console screen"),
        }
    }
}

impl DedicatedBackend {
    /// Plug and mode (`DP-3\n1920x1080@60`) of the main screen of the console setup, if it is
    /// used and plugged in.
    fn chosen_screen(&self, json: &str) -> Option<String> {
        let wanted = (self.setup)();
        if !wanted.enabled {
            return None;
        }
        let screens = setup::screens::parse(json, |_| None)?;
        let Some(layout) = wanted.layout(&screens) else {
            tracing::warn!(screen = wanted.main_screen, "console screen not plugged in");
            return None;
        };
        let main = layout.into_iter().next()?;
        Some(match main.mode {
            // gamescope takes whole Hz.
            Some(m) => format!("{}\n{}x{}@{}", main.connector, m.width, m.height, m.hz()),
            None => main.connector,
        })
    }
}

impl SessionBackend for DedicatedBackend {
    fn name(&self) -> &str {
        self.manager().map_or("dedicated", Manager::name)
    }

    fn is_available(&self) -> bool {
        self.missing().is_none()
    }

    fn current_mode(&self) -> CoreResult<Mode> {
        Ok(if self.env.in_lico_session() {
            Mode::Console
        } else {
            Mode::Desktop
        })
    }

    fn switch_to(&self, mode: Mode) -> CoreResult<()> {
        let fail = |what: &str, why: String| {
            CoreError::backend(what.to_owned(), std::io::Error::other(why))
        };
        // Leaving the lico session: the session script restores the desktop when lico quits.
        if mode == Mode::Desktop || self.env.in_lico_session() {
            return Ok(());
        }
        let helper = self
            .files
            .helper()
            .ok_or_else(|| fail("cannot switch", "helper missing".into()))?;
        let session = self
            .env
            .session_id
            .as_deref()
            .ok_or_else(|| fail("cannot switch", "no logind session id".into()))?;
        let (Some(manager), Some(desktop), Some((back, _))) = (
            self.manager(),
            desktops::find(&self.env),
            self.return_session(),
        ) else {
            return Err(fail("cannot switch", "unknown desktop session".into()));
        };
        if let Some(dir) = self.files.return_session.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(
            &self.files.return_session,
            format!("{back}\n{}\n", manager.name()),
        )
        .map_err(|e| CoreError::backend("cannot remember the desktop session", e))?;
        self.remember_screen();
        let helper = helper.to_string_lossy();
        self.runner
            .run(
                "pkexec",
                &[&helper, "console", manager.name(), session, &back],
            )
            .map_err(|e| fail("cannot prepare the console session", e))?;
        tracing::info!(
            session,
            manager = manager.name(),
            "console session prepared: asking the desktop to log out"
        );
        if manager.logs_in_again() {
            self.watch_cancelled_logout(session, &helper);
        }
        let mut done = Ok(());
        for (program, args) in desktop.logout {
            done = self.runner.run(program, args);
        }
        match done {
            Err(err) if desktop.answers => {
                // Undo, so the next login is not unexpectedly the console.
                let _ = self.runner.run("pkexec", &[&helper, "cancel"]);
                Err(fail("cannot end the desktop session", err))
            }
            Err(err) => {
                tracing::debug!(%err, "the compositor left without an answer");
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }
}

impl DedicatedBackend {
    fn watch_cancelled_logout(&self, session: &str, helper: &str) {
        let check = [
            "--user",
            "--collect",
            "--quiet",
            CANCEL_CHECK,
            "sh",
            "-c",
            CANCEL_SCRIPT,
            "sh",
            session,
            helper,
        ];
        if let Err(err) = self.runner.run("systemd-run", &check) {
            tracing::warn!(%err, "a cancelled logout will not be noticed");
        }
    }
}

#[cfg(test)]
#[path = "dedicated_tests.rs"]
mod tests;
