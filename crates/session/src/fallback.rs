//! `FallbackBackend` (implements `SessionBackend`): console mode is lico fullscreen inside the
//! current desktop session (works everywhere, used when the dedicated session is unavailable
//! or broken). Entering console starts a new `lico --mode console --replace` (the caller then
//! quits); leaving it needs nothing: the desktop is still underneath.

use std::fs::File;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use lico_core::model::Mode;
use lico_core::services::SessionBackend;
use lico_core::{CoreError, CoreResult};

/// Starts the console lico (mocked in tests).
pub trait Spawner: Send + Sync {
    /// Starts `program args` detached from this process.
    fn spawn(&self, program: &str, args: &[&str]) -> std::io::Result<()>;
}

/// `Spawner` on the real system: own process group, output written to `log`.
pub struct SystemSpawner {
    /// Replaced at each start; `None` or not writable = output dropped.
    pub log: Option<PathBuf>,
}

impl Spawner for SystemSpawner {
    fn spawn(&self, program: &str, args: &[&str]) -> std::io::Result<()> {
        use std::os::unix::process::CommandExt;
        let log = self.log.as_ref().and_then(|path| {
            std::fs::create_dir_all(path.parent()?).ok()?;
            File::create(path).ok()
        });
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log.map_or_else(Stdio::null, Stdio::from))
            .process_group(0)
            .spawn()
            .map(|_| ())
    }
}

/// Console mode on top of the desktop.
pub struct FallbackBackend {
    /// A display server is reachable.
    pub graphical: bool,
    /// Path of the lico binary to start.
    pub program: String,
    /// Extra arguments kept for the new process (`--log-level ...`).
    pub extra_args: Vec<String>,
    pub spawner: Box<dyn Spawner>,
    mode: Mutex<Mode>,
}

impl FallbackBackend {
    pub fn new(
        graphical: bool,
        program: String,
        extra_args: Vec<String>,
        spawner: Box<dyn Spawner>,
        mode: Mode,
    ) -> Self {
        Self {
            graphical,
            program,
            extra_args,
            spawner,
            mode: Mutex::new(mode),
        }
    }
}

impl SessionBackend for FallbackBackend {
    fn name(&self) -> &str {
        "fallback"
    }

    fn is_available(&self) -> bool {
        self.graphical
    }

    fn current_mode(&self) -> CoreResult<Mode> {
        Ok(*self.mode.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn switch_to(&self, mode: Mode) -> CoreResult<()> {
        if mode == Mode::Console {
            let mut args = vec!["--mode", "console", "--replace"];
            args.extend(self.extra_args.iter().map(String::as_str));
            self.spawner
                .spawn(&self.program, &args)
                .map_err(|e| CoreError::backend("cannot start console mode", e))?;
        }
        *self.mode.lock().unwrap_or_else(|e| e.into_inner()) = mode;
        tracing::info!(?mode, "switched mode (fallback)");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Default)]
    struct Recorder(Arc<Mutex<Vec<String>>>);

    impl Spawner for Recorder {
        fn spawn(&self, program: &str, args: &[&str]) -> std::io::Result<()> {
            self.0
                .lock()
                .unwrap()
                .push(format!("{program} {}", args.join(" ")));
            Ok(())
        }
    }

    #[test]
    fn console_starts_a_replacing_lico_and_desktop_does_nothing() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let backend = FallbackBackend::new(
            true,
            "/usr/bin/lico".into(),
            vec!["--log-level".into(), "debug".into()],
            Box::new(Recorder(calls.clone())),
            Mode::Desktop,
        );
        assert!(backend.is_available());
        backend.switch_to(Mode::Console).unwrap();
        assert_eq!(backend.current_mode().unwrap(), Mode::Console);
        backend.switch_to(Mode::Desktop).unwrap();
        assert_eq!(
            *calls.lock().unwrap(),
            vec!["/usr/bin/lico --mode console --replace --log-level debug"]
        );
    }
}
