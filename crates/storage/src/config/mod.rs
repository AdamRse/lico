//! `config.toml` and emulator profile files: schema (`Config` and its sections), defaults, validation and lenient loading.
//! A broken section falls back to its defaults and is reported as a `ConfigIssue`; lico keeps running.
//! Must not hold business rules; consumers map these plain types to their own (e.g. core `Mode`).

mod ambience;
mod background;
mod console_setup;
mod edit;
mod emulator;
mod input;
mod load;
mod nas;
mod proton;
mod saves;
mod sections;

use std::fmt;
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;

pub use ambience::Ambience;
pub use background::Background;
pub use console_setup::ConsoleSetupConfig;
pub use edit::{EditValue, edit_text, set_values};
pub use emulator::{
    EXAMPLE_PROFILE_TOML, LoadedProfiles, ProfileFiles, TEMPLATES, load_or_init_profiles,
    load_profile, parse_profile, templates,
};
pub use input::{Bindings, Input};
pub use load::{load_or_init, parse, save};
pub use nas::{DEFAULT_SAVES_PATH, Nas};
pub use proton::{Proton, RELEASES_URL};
pub use saves::{MANIFEST_URL, Saves};
pub use sections::{
    Emulators, General, MetadataKeys, SourceConfig, Sources, StartMode, SwitchMode, default_sources,
};

/// Version of the config schema written by this build.
pub const CONFIG_VERSION: u32 = 1;

/// Commented default config, written when `config.toml` is missing.
pub const DEFAULT_CONFIG_TOML: &str = include_str!("default_config.toml");

/// The whole `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Config {
    pub config_version: u32,
    pub general: General,
    pub input: Input,
    pub sources: Sources,
    pub emulators: Emulators,
    pub nas: Nas,
    pub metadata: MetadataKeys,
    pub saves: Saves,
    pub proton: Proton,
    pub console_setup: ConsoleSetupConfig,
    pub background: Background,
    pub ambience: Ambience,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            general: General::default(),
            input: Input::default(),
            sources: default_sources(),
            emulators: Emulators::default(),
            nas: Nas::default(),
            metadata: MetadataKeys::default(),
            saves: Saves::default(),
            proton: Proton::default(),
            console_setup: ConsoleSetupConfig::default(),
            background: Background::default(),
            ambience: Ambience::default(),
        }
    }
}

impl Config {
    /// Settings of source `id`; unknown sources are enabled with defaults.
    pub fn source(&self, id: &str) -> SourceConfig {
        self.sources.get(id).cloned().unwrap_or_default()
    }
}

/// A config section: deserializable with defaults and self-validating.
pub(crate) trait Section: DeserializeOwned + Default {
    /// Table name in `config.toml`.
    const NAME: &'static str;

    /// Rules serde cannot express; the error is shown to the user.
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}

/// A non-fatal config problem: the faulty part was replaced by defaults or skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigIssue {
    /// File the problem is in.
    pub file: PathBuf,
    /// Section or key concerned, `None` for the whole file.
    pub section: Option<String>,
    pub message: String,
}

impl fmt::Display for ConfigIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file.display())?;
        if let Some(section) = &self.section {
            write!(f, " [{section}]")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// Result of loading: the config to use and what was wrong in the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedConfig {
    pub config: Config,
    pub issues: Vec<ConfigIssue>,
}
