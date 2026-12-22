//! Session wiring: detects the graphical environment, builds the session backends (dedicated
//! session per display manager: SDDM; fallback) and picks one from `[general] switch_mode`, falling
//! back automatically. Must not hold business logic: it only assembles `session`.

use std::path::PathBuf;
use std::sync::Arc;

use ::session::{
    DuringGame, Environment, FallbackBackend, GameHelp, HideCursor, HideSteam, HideSteamX11,
    KeepFullscreen, KwinStacking, Preference, SddmBackend, SddmFiles, SystemProbe, SystemRunner,
    SystemSpawner,
};
use lico_core::services::{SessionBackend, WindowStacking};
use storage::config::{self, SwitchMode};
use ui_desktop::DedicatedState;

use crate::startup::Startup;

/// Every session backend of this PC, built once at start; `pick` chooses one from the switch
/// method (again after the desktop window changed it). `dev` runs (`--windowed`, `--demo`) always
/// use the fallback: a test must never log the user out.
pub struct Sessions {
    pub env: Environment,
    fallback: Arc<dyn SessionBackend>,
    sddm: Arc<SddmBackend>,
    /// Dedicated sessions, one per display manager.
    dedicated: Vec<Arc<dyn SessionBackend>>,
    dev: bool,
}

/// Log of a console started over the desktop, next to the dedicated session's `session.log`.
fn console_log() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(state.join("lico/console.log"))
}

impl Sessions {
    /// Detects the graphical environment and builds the backends.
    pub fn detect(startup: &Startup, forwarded: Vec<String>, dev: bool) -> Self {
        let env = session::detect(&SystemProbe);
        log_environment(&env);
        let exe = std::env::current_exe().ok();
        let program = exe
            .as_ref()
            .map_or_else(|| "lico".into(), |p| p.to_string_lossy().into_owned());
        let fallback: Arc<dyn SessionBackend> = Arc::new(FallbackBackend::new(
            env.graphical,
            program,
            forwarded,
            Box::new(SystemSpawner { log: console_log() }),
            startup.mode,
        ));
        let sddm = Arc::new(SddmBackend {
            env: env.clone(),
            files: SddmFiles::standard(exe.as_deref(), &startup.paths.data),
            path: std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect())
                .unwrap_or_default(),
            runner: Box::new(SystemRunner),
            setup: {
                let file = startup.paths.config_file();
                Box::new(move || config::load_or_init(&file).config.console_setup.setup())
            },
            nvidia: ::session::nvidia_loaded(),
        });
        if let Some(why) = sddm.missing() {
            tracing::info!(why, "SDDM dedicated session unavailable");
        }
        Self {
            env,
            fallback,
            dedicated: vec![sddm.clone()],
            sddm,
            dev,
        }
    }

    /// What choosing the dedicated session would do now, for the desktop window (never used in
    /// dev runs). Reads the screens: they and the settings may change while the window is open.
    pub fn dedicated_state(&self) -> impl Fn() -> DedicatedState + 'static {
        let (sddm, dev) = (Arc::clone(&self.sddm), self.dev);
        move || {
            if dev || sddm.not_installed().is_some() {
                DedicatedState::Unavailable
            } else if sddm.black_screen().is_some() {
                DedicatedState::BlackScreen
            } else {
                DedicatedState::Usable
            }
        }
    }

    /// The backend for switch method `mode`, with automatic fallback.
    pub fn pick(&self, mode: SwitchMode) -> Arc<dyn SessionBackend> {
        let preference = match mode {
            SwitchMode::DedicatedSession if !self.dev => Preference::DedicatedSession,
            _ => Preference::Fallback,
        };
        let selected = session::select(preference, &self.dedicated, Arc::clone(&self.fallback));
        if selected.fell_back {
            tracing::warn!(
                backend = selected.backend.name(),
                "dedicated session unavailable: console mode runs on top of the desktop"
            );
        } else {
            tracing::info!(backend = selected.backend.name(), "mode switching ready");
        }
        selected.backend
    }
}

/// Compositor help to show the Guide menu over a game: KWin on Plasma, else none (the console
/// maps its window again, which gamescope honours).
pub fn stacking(env: &Environment) -> Option<Arc<dyn WindowStacking>> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
    let kwin = KwinStacking::for_environment(env, dir, std::process::id())?;
    tracing::info!("Guide menu raised over games through KWin");
    Some(Arc::new(kwin))
}

/// What lico arranges while a game runs. On top of Plasma, through KWin: window kept fullscreen,
/// Steam's progress windows hidden, still mouse cursor hidden after `hide_cursor_s` (0 = never).
/// In gamescope only Steam's windows are left to do.
pub fn game_help(env: &Environment, hide_cursor_s: u64) -> Option<GameHelp> {
    if env.in_lico_session() || env.gamescope {
        return Some(GameHelp(vec![Box::new(HideSteamX11::default())]));
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let kwin = KwinStacking::for_environment(env, dir, std::process::id())?;
    let (dir, pid) = (kwin.dir, kwin.pid);
    let mut help: Vec<Box<dyn DuringGame>> = vec![
        Box::new(KeepFullscreen {
            runner: kwin.runner,
            dir: dir.clone(),
            pid,
        }),
        Box::new(HideSteam {
            runner: Box::new(SystemRunner),
            dir: dir.clone(),
            pid,
        }),
    ];
    if hide_cursor_s > 0 {
        let runner = Box::new(SystemRunner);
        help.push(Box::new(HideCursor::new(runner, dir, pid, hide_cursor_s)));
    }
    Some(GameHelp(help))
}

fn log_environment(env: &Environment) {
    tracing::info!(
        session_type = env.session_type.as_deref().unwrap_or("?"),
        desktop = env.desktop.as_deref().unwrap_or("?"),
        display_manager = env.display_manager.as_deref().unwrap_or("?"),
        graphical = env.graphical,
        "graphical environment"
    );
}
