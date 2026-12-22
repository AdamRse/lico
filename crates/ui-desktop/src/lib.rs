//! Small desktop management UI: sidebar with library (game sheet with labels, store-less game
//! editor), labels (rename/delete, smart filters), emulators (profiles from templates), saves
//! (locations, versions), NAS (connection, save states, copies) and settings. `settings`, `native_form`, `emulator_form` and
//! `filter_form` are pure logic; `library`, `game_sheet`, `labels_page`, `emulators`,
//! `saves_page` and `shell` bind the Slint window.
//! Must not do I/O itself; talks to services through core traits and `SettingsStore`.

mod emulator_form;
mod emulators;
mod filter_form;
mod game_sheet;
mod labels_page;
mod library;
mod nas_form;
mod nas_page;
mod native_form;
mod saves_page;
mod settings;
mod sheet_art;
mod shell;

pub use emulators::InstallCheck;
pub use library::FilePicker;
pub use settings::{ApiKeys, EmergencyExit, NasSettings, SettingsStore};
pub use sheet_art::ArtPreview;
pub use shell::{DesktopError, DesktopExit, DesktopOptions, DesktopServices, run};

// Generated code: not subject to the workspace lints (`unsafe` comes from Slint's macros, D015).
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod generated {
    slint::include_modules!();
}
