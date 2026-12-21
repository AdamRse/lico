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

/// Puts the console window above a running game and gives the screen back, when the compositor
/// does not let a client do it by mapping its window again (KWin's focus stealing prevention).
pub trait WindowStacking: Send + Sync {
    /// Short name for logs (e.g. `kwin`).
    fn name(&self) -> &str;
    /// Activates lico's window above every other window.
    fn raise(&self) -> CoreResult<()>;
    /// Activates the window just below lico (the game).
    fn lower(&self) -> CoreResult<()>;
}
