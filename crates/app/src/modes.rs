//! Session wiring: detects the graphical environment, builds the session backends (dedicated
//! session per display manager, fallback) and picks one from `[general] switch_mode`, falling
//! back automatically. Must not hold business logic: it only assembles `session`.

use std::sync::Arc;

use ::session::{Environment, FallbackBackend, Preference, SystemProbe, SystemSpawner};
use lico_core::services::SessionBackend;
use storage::config::SwitchMode;

use crate::startup::Startup;

/// The backend switching modes, chosen once at start.
pub fn backend(startup: &Startup, forwarded: Vec<String>) -> Arc<dyn SessionBackend> {
    let env = session::detect(&SystemProbe);
    log_environment(&env);
    let program = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "lico".into());
    let fallback: Arc<dyn SessionBackend> = Arc::new(FallbackBackend::new(
        env.graphical,
        program,
        forwarded,
        Box::new(SystemSpawner),
        startup.mode,
    ));
    // Dedicated sessions, one per display manager (SDDM: step 18).
    let dedicated: Vec<Arc<dyn SessionBackend>> = Vec::new();
    let preference = match startup.config.general.switch_mode {
        SwitchMode::DedicatedSession => Preference::DedicatedSession,
        SwitchMode::Fallback => Preference::Fallback,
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
