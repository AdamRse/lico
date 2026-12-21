//! Small desktop management UI: sidebar with library, emulators, saves, NAS and settings.
//! `settings` is pure logic (emergency exit form); `shell` binds the Slint window.
//! Must not do I/O itself; talks to services through core traits and `SettingsStore`.

mod settings;
mod shell;

pub use settings::{EmergencyExit, SettingsStore};
pub use shell::{DesktopError, DesktopOptions, DesktopServices, run};

// Generated code: not subject to the workspace lints (`unsafe` comes from Slint's macros, D015).
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod generated {
    slint::include_modules!();
}
