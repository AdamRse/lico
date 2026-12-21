//! Session wiring: detects the graphical environment, builds the session backends (dedicated
//! session per display manager: SDDM; fallback) and picks one from `[general] switch_mode`, falling
//! back automatically. Must not hold business logic: it only assembles `session`.

use std::sync::Arc;

use ::session::{
    Environment, FallbackBackend, Preference, SddmBackend, SddmFiles, SystemProbe, SystemRunner,
    SystemSpawner,
};
use lico_core::services::SessionBackend;
use storage::config::SwitchMode;

use crate::startup::Startup;

/// The backend switching modes, chosen once at start. `dev` runs (`--windowed`, `--demo`) always
/// use the fallback: a test must never log the user out.
pub fn backend(startup: &Startup, forwarded: Vec<String>, dev: bool) -> Arc<dyn SessionBackend> {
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
        Box::new(SystemSpawner),
        startup.mode,
    ));
    // Dedicated sessions, one per display manager.
    let sddm = SddmBackend {
        env: env.clone(),
        files: SddmFiles::standard(exe.as_deref(), &startup.paths.data),
        path: std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default(),
        runner: Box::new(SystemRunner),
    };
    if let Some(why) = sddm.missing() {
        tracing::info!(why, "SDDM dedicated session unavailable");
    }
    let dedicated: Vec<Arc<dyn SessionBackend>> = vec![Arc::new(sddm)];
    let preference = match startup.config.general.switch_mode {
        SwitchMode::DedicatedSession if !dev => Preference::DedicatedSession,
        _ => Preference::Fallback,
    };
    let selected = session::select(preference, &dedicated, fallback);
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

fn log_environment(env: &Environment) {
    tracing::info!(
        session_type = env.session_type.as_deref().unwrap_or("?"),
        desktop = env.desktop.as_deref().unwrap_or("?"),
        display_manager = env.display_manager.as_deref().unwrap_or("?"),
        graphical = env.graphical,
        "graphical environment"
    );
}
