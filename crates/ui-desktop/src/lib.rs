//! Small desktop management UI: sidebar with library (store-less game editor), emulators,
//! saves, NAS and settings. `settings` and `native_form` are pure logic; `library` and `shell`
//! bind the Slint window.
//! Must not do I/O itself; talks to services through core traits and `SettingsStore`.

mod library;
mod native_form;
mod settings;
mod shell;

pub use library::FilePicker;
pub use settings::{EmergencyExit, SettingsStore};
pub use shell::{DesktopError, DesktopOptions, DesktopServices, run};

// Generated code: not subject to the workspace lints (`unsafe` comes from Slint's macros, D015).
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod generated {
    slint::include_modules!();
}
