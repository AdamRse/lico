//! `PowerControl`: suspend, reboot or power off the PC (console mode global menu).
//! Implemented with logind/systemd standards in `session`.

use crate::error::CoreResult;

/// A power action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerAction {
    Suspend,
    Reboot,
    PowerOff,
}

/// Runs power actions.
pub trait PowerControl: Send + Sync {
    /// Requests `action`; returns once the request is sent (the system acts asynchronously).
    fn request(&self, action: PowerAction) -> CoreResult<()>;
}
