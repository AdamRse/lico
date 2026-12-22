//! Console mode UI (gamepad-first, fullscreen): library grid with filters and recent games,
//! game page, global (Guide) menu, settings, confirmations.
//! `library` and `state` are pure logic (what is shown, what a button does); `view` pushes them to
//! the Slint window (`ui/console.slint`), `shell` connects input, services and window.
//! Must not do I/O itself; talks to services through core traits.

mod art;
pub mod library;
mod shell;
pub mod state;
mod view;

pub use shell::{ConsoleError, ConsoleOptions, ConsoleServices, ConsoleSettings, run};

// Generated code: not subject to the workspace lints (`unsafe` comes from Slint's macros, D015).
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod generated {
    slint::include_modules!();
}
