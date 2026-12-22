//! Shared Slint theme tokens (Nocturne), fonts and components used by both UIs.
//! The components live in `ui/*.slint` (entry point `ui/lib.slint`, imported as `"@lico-ui"`);
//! this Rust side only selects the renderer and the language.
//! Must not contain screen layouts nor business logic.

use std::fmt;

/// The requested language has no bundled catalog; the UI stays in English (source strings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownLanguage(pub String);

impl fmt::Display for UnknownLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no translation bundled for language `{}`", self.0)
    }
}

impl std::error::Error for UnknownLanguage {}

/// Freedesktop application id: the name of the installed `lico.desktop` entry.
const APP_ID: &str = "lico";

/// Ties the windows to `lico.desktop` (icon and name in the task bar). To be called after the
/// first component is created and before it is shown.
pub fn set_app_id() -> Result<(), slint::PlatformError> {
    slint::set_xdg_app_id(APP_ID)
}

/// Selects the UI language among the catalogs bundled at build time (`i18n/<lang>/`).
/// `pt_BR` falls back to `pt`; `en` selects the source strings. Slint requires this to be
/// called after the first component is created.
pub fn select_language(code: &str) -> Result<(), UnknownLanguage> {
    slint::select_bundled_translation(code).map_err(|_| UnknownLanguage(code.to_owned()))
}
