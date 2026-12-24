//! Small desktop management UI. One folder per sidebar section (`library`, `labels`, `emulators`,
//! `saves`, `nas`, `screens`, `settings`): `mod.rs` binds the section's Slint global (`ui/<section>.slint`)
//! to the services, `form`/`rules`/`combo` files hold its pure, tested logic. `bind` and `picker`
//! are the shared helpers, `shell` builds the window.
//! Must not do I/O itself; talks to services through core traits and `SettingsStore`.

mod bind;
mod emulators;
mod labels;
mod library;
mod nas;
mod picker;
mod saves;
mod screens;
mod settings;
mod shell;

pub use emulators::{InstallCheck, OwnProgram};
pub use library::{ArtPreview, InfoFound, LibraryChanged};
pub use picker::FilePicker;
pub use settings::{
    ApiKeys, BackgroundSettings, DedicatedState, EmergencyExit, NasSettings, SettingsStore,
};
pub use shell::{DesktopError, DesktopExit, DesktopOptions, DesktopServices, run};

// Generated code: not subject to the workspace lints (`unsafe` comes from Slint's macros, D015).
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod generated {
    slint::include_modules!();
}
