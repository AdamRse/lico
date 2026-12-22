//! Screens and sound wiring: builds `session::setup::DesktopSetup`, applies the user's console
//! setup when console mode starts, restores it before a power off (Plasma remembers the screens
//! of the last session) and runs `lico --restore-setup`. Must not hold rules.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use lico_core::CoreResult;
use lico_core::services::{PowerAction, PowerControl};
use session::setup::{Active, DesktopSetup, screen_model, wait_parent};
use session::{Environment, SystemProbe, SystemRunner};
use storage::Paths;
use storage::config::Config;

/// The screens and sound of this PC.
pub fn service(paths: &Paths, env: &Environment) -> DesktopSetup {
    let plasma = env
        .desktop
        .as_deref()
        .is_some_and(|d| d.split(':').any(|part| part == "kde"));
    DesktopSetup {
        runner: Box::new(SystemRunner),
        file: paths.data.join("desktop-setup.json"),
        screens: plasma && !env.in_lico_session(),
        guard: std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().into_owned()),
        runtime_dir: std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        model: screen_model,
        sleep: std::thread::sleep,
    }
}

/// Applies the console setup of the settings; `None` when there is none or it cannot be used
/// (console mode then runs on the desktop's screens).
pub fn enter(config: &Config, setup: Arc<DesktopSetup>) -> Option<Arc<Active>> {
    let wanted = config.console_setup.setup();
    if !wanted.enabled {
        return None;
    }
    Active::start(setup, wanted)
        .map(Arc::new)
        .inspect_err(|err| {
            let cause = std::error::Error::source(err).map(ToString::to_string);
            tracing::error!(%err, cause, "console setup not applied");
        })
        .ok()
}

/// `lico --restore-setup`: puts the desktop back if needed.
pub fn restore_and_exit(after_parent: bool) -> Result<()> {
    if after_parent {
        wait_parent();
    }
    let paths = Paths::from_env().context("cannot locate lico folders")?;
    service(&paths, &session::detect(&SystemProbe))
        .restore()
        .context("cannot put the desktop's screens and sound back")
}

/// Power control putting the desktop's screens back before the session ends.
pub struct RestoringPower<P> {
    pub active: Option<Arc<Active>>,
    pub inner: P,
}

impl<P: PowerControl> PowerControl for RestoringPower<P> {
    fn request(&self, action: PowerAction) -> CoreResult<()> {
        if let (Some(active), PowerAction::Reboot | PowerAction::PowerOff) = (&self.active, action)
        {
            active.leave();
        }
        self.inner.request(action)
    }
}
