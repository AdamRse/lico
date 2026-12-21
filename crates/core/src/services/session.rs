//! `SessionBackend`: switches between console and desktop mode (SDDM session, fallback...).
//! One impl per display manager; uses freedesktop/logind standards, never KDE APIs.

use crate::error::CoreResult;
use crate::model::Mode;

/// A way of switching modes.
pub trait SessionBackend: Send + Sync {
    /// Short name for logs and settings (e.g. `sddm`, `fallback`).
    fn name(&self) -> &str;
    /// Whether this backend can work on this system (display manager present, session installed...).
    fn is_available(&self) -> bool;
    /// Mode currently active.
    fn current_mode(&self) -> CoreResult<Mode>;
    /// Prepares `mode` (starts it, or sets up the session that will run it); the caller then
    /// quits lico. May end the current graphical session.
    fn switch_to(&self, mode: Mode) -> CoreResult<()>;
}
