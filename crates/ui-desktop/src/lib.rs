//! Small desktop management UI: sidebar with library (store-less game editor), emulators
//! (profiles from templates), saves, NAS and settings. `settings`, `native_form` and
//! `emulator_form` are pure logic; `library`, `emulators` and `shell` bind the Slint window.
//! Must not do I/O itself; talks to services through core traits and `SettingsStore`.

mod emulator_form;
mod emulators;
mod library;
mod native_form;
mod settings;
mod shell;

pub use emulators::InstallCheck;
pub use library::FilePicker;
pub use settings::{EmergencyExit, SettingsStore};
pub use shell::{DesktopError, DesktopOptions, DesktopServices, run};

// Generated code: not subject to the workspace lints (`unsafe` comes from Slint's macros, D015).
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod generated {
    slint::include_modules!();
}
