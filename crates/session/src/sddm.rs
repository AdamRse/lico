//! `SddmBackend` (implements `SessionBackend`): console mode as a dedicated Wayland session
//! ("lico": gamescope + lico) started by SDDM. Entering it: remember the desktop session, ask
//! the helper (through pkexec) for a one-shot autologin into lico, then ask Plasma to log out.
//! Never `loginctl terminate-session`: it kills `sddm-helper`, which SDDM takes for a refused
//! password, so it starts nothing and the screen stays frozen (D045). Leaving it: lico quits; the session script sets the one-shot
//! autologin back to the remembered desktop session (D036). Files are installed by packaging.

use std::path::{Path, PathBuf};
use std::process::Command;

use lico_core::model::Mode;
use lico_core::model::setup::ConsoleSetup;
use lico_core::services::SessionBackend;
use lico_core::{CoreError, CoreResult};

use crate::env::Environment;
use crate::{plasma, sddm_conf, setup};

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
pub struct SddmFiles {
    /// Candidate paths of `lico-session-helper`, first existing one wins.
    pub helpers: Vec<PathBuf>,
    /// Folders where the `lico.desktop` session may be installed.
    pub session_dirs: Vec<PathBuf>,
    /// File remembering the desktop session to go back to (read by the session script).
    pub return_session: PathBuf,
    /// File naming the screen for gamescope, and its mode on a second line when the user chose
    /// the console's screens (read by the session script).
    pub console_screen: PathBuf,
    /// SDDM's own configuration file, read after lico's drop-in.
    pub sddm_conf: PathBuf,
}

impl SddmFiles {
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
            sddm_conf: PathBuf::from("/etc/sddm.conf"),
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

/// Dedicated session through SDDM.
pub struct SddmBackend {
    pub env: Environment,
    pub files: SddmFiles,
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
const PROGRAMS: [&str; 4] = ["pkexec", "gamescope", "loginctl", "gdbus"];

/// The logout may be cancelled (an application asks to save): after this delay, if the desktop
/// session is still there, the prepared autologin is removed.
const CANCEL_CHECK: &str = "--on-active=120";
const CANCEL_SCRIPT: &str = r#"case "$(loginctl show-session "$1" -p State --value 2>/dev/null)" in active|online) exec pkexec "$2" restore ;; esac"#;

impl SddmBackend {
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
        let (program, args) = plasma::SCREENS;
        let json = self.runner.output(program, args)?;
        let chosen = self.chosen_screen(&json)?;
        let chosen = chosen.lines().next()?;
        (plasma::main_screen(&json)? != chosen).then(|| chosen.to_owned())
    }

    /// What this PC lacks for the dedicated session, whatever the screens.
    pub fn not_installed(&self) -> Option<String> {
        if self.env.display_manager.as_deref() != Some("sddm") {
            return Some(format!(
                "display manager is {}",
                self.env.display_manager.as_deref().unwrap_or("unknown")
            ));
        }
        // Each desktop has its own clean logout; only Plasma's is known.
        if self.env.desktop.as_deref() != Some("kde") && !self.env.in_lico_session() {
            return Some("the desktop is not KDE Plasma".into());
        }
        if self.files.helper().is_none() || !self.files.session_installed() {
            return Some(
                "the lico session is not installed (use the .deb or install.sh as root)".into(),
            );
        }
        if let Some(key) = self.autologin_override() {
            return Some(format!(
                "{} sets {key} in [Autologin], which overrides lico's: move that section to a file in /etc/sddm.conf.d/",
                self.files.sddm_conf.display()
            ));
        }
        PROGRAMS
            .iter()
            .find(|p| !self.has_program(p))
            .map(|p| format!("{p} is not installed"))
    }

    /// Autologin key of SDDM's own file that would win over the one-shot autologin (D054).
    fn autologin_override(&self) -> Option<&'static str> {
        if self.env.in_lico_session() {
            return None;
        }
        let conf = std::fs::read(&self.files.sddm_conf).ok()?;
        sddm_conf::autologin_override(&String::from_utf8_lossy(&conf))
    }
}

impl SddmBackend {
    /// Writes the screen of the console for the session script: the one chosen in the settings,
    /// else the main screen of the desktop. Left alone, gamescope may pick a screen the user has
    /// turned off, and the preferred mode of a TV (often 4K at 24 Hz).
    fn remember_screen(&self) {
        let (program, args) = plasma::SCREENS;
        let json = self.runner.output(program, args);
        let screen = json.as_deref().and_then(|json| {
            self.chosen_screen(json)
                .or_else(|| plasma::main_screen(json))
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

impl SddmBackend {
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

impl SessionBackend for SddmBackend {
    fn name(&self) -> &str {
        "sddm"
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
        if let Some(name) = &self.env.session_name {
            if let Some(dir) = self.files.return_session.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::fs::write(&self.files.return_session, format!("{name}\n"))
                .map_err(|e| CoreError::backend("cannot remember the desktop session", e))?;
        }
        self.remember_screen();
        let helper = helper.to_string_lossy();
        self.runner
            .run("pkexec", &[&helper, "console"])
            .map_err(|e| fail("cannot prepare the console session", e))?;
        tracing::info!(
            session,
            "console session prepared: asking Plasma to log out"
        );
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
            &helper,
        ];
        if let Err(err) = self.runner.run("systemd-run", &check) {
            tracing::warn!(%err, "a cancelled logout will not be noticed");
        }
        let (program, args) = plasma::LOGOUT;
        if let Err(err) = self.runner.run(program, args) {
            // Undo, so the next login is not unexpectedly the console.
            let _ = self.runner.run("pkexec", &[&helper, "restore"]);
            return Err(fail("cannot end the desktop session", err));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "sddm_tests.rs"]
mod tests;
