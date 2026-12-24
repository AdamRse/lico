//! `SettingsStore`: the settings the desktop UI reads and saves, as plain types (`EmergencyExit`,
//! `ApiKeys`, `NasSettings`, `BackgroundSettings`, core's `ConsoleSetup`). Implemented by the app on `config.toml` (`app/src/settings.rs`).

use lico_core::model::setup::ConsoleSetup;

/// Emergency exit settings as stored in `[input]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmergencyExit {
    /// Gamepad buttons held together; empty = disabled.
    pub buttons: Vec<String>,
    pub hold_ms: u64,
    /// Keyboard shortcut (shown, not edited here).
    pub keyboard: String,
}

/// API keys of the online artwork sources as stored in `[metadata]` (empty = not set).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiKeys {
    pub steamgriddb: String,
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
}

/// `[nas]` settings the desktop edits (empty optional texts = unset).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NasSettings {
    pub enabled: bool,
    /// Protocol (`sftp`, `rsync`; `folder` for a mounted share).
    pub backend: String,
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    pub ssh_key: Option<String>,
    /// lico's folder on the NAS.
    pub path: String,
    pub games_dir: String,
}

/// `[background]` settings: what stays active while lico is closed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackgroundSettings {
    /// Icon next to the clock from login on.
    pub start_at_login: bool,
    /// The gamepad combo starts console mode.
    pub gamepad_start: bool,
    pub buttons: Vec<String>,
    pub hold_ms: u64,
}

/// Reads and writes lico settings (implemented by the app on `config.toml`).
pub trait SettingsStore {
    /// Current emergency exit settings.
    fn emergency_exit(&self) -> EmergencyExit;
    /// Saves the gamepad combo and hold time; the error is shown to the user.
    fn set_emergency_exit(&self, buttons: &[String], hold_ms: u64) -> Result<(), String>;
    /// Current artwork API keys.
    fn api_keys(&self) -> ApiKeys;
    /// Saves the artwork API keys (trimmed); the error is shown to the user.
    fn set_api_keys(&self, keys: &ApiKeys) -> Result<(), String>;
    /// Whether console mode uses the dedicated session (else on top of the desktop).
    fn dedicated_session(&self) -> bool;
    /// Saves the switch method; the error is shown to the user.
    fn set_dedicated_session(&self, on: bool) -> Result<(), String>;
    /// Current NAS settings.
    fn nas(&self) -> NasSettings;
    /// Saves the NAS settings; the error is shown to the user.
    fn set_nas(&self, settings: &NasSettings) -> Result<(), String>;
    /// Whether installed games are also saved on the NAS (when there is one).
    fn keep_installers(&self) -> bool;
    /// Saves it; the error is shown to the user.
    fn set_keep_installers(&self, on: bool) -> Result<(), String>;
    /// Whether a NAS password is stored (never given back to the UI).
    fn has_nas_password(&self) -> bool;
    /// Stores the NAS password encrypted, or forgets it; the error is shown to the user.
    fn set_nas_password(&self, password: Option<&str>) -> Result<(), String>;
    /// Screens and sound of console mode.
    fn console_setup(&self) -> ConsoleSetup;
    /// Saves the console setup; the error is shown to the user.
    fn set_console_setup(&self, setup: &ConsoleSetup) -> Result<(), String>;
    /// Whether lico manages GE-Proton builds by itself.
    fn proton_auto(&self) -> bool;
    /// Saves it; the error is shown to the user.
    fn set_proton_auto(&self, on: bool) -> Result<(), String>;
    /// Whether builds are also downloaded while a game runs.
    fn proton_during_games(&self) -> bool;
    /// Saves it; the error is shown to the user.
    fn set_proton_during_games(&self, on: bool) -> Result<(), String>;
    /// Whether console mode uses the PC's performance power mode.
    fn performance_mode(&self) -> bool;
    /// Saves it; the error is shown to the user.
    fn set_performance_mode(&self, on: bool) -> Result<(), String>;
    /// What stays active while lico is closed.
    fn background(&self) -> BackgroundSettings;
    /// Saves it and puts it into effect at once; the error is shown to the user.
    fn set_background(&self, settings: &BackgroundSettings) -> Result<(), String>;
}
