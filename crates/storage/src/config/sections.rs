//! Sections of `config.toml` besides input: general (language, modes, quit delay), sources,
//! emulators, nas, metadata.
//! Each section has serde defaults (missing keys keep their default) and its own `validate`.
//! Must not do I/O: paths are only stored as written by the user.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Section;

/// `[general]`: language and modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// UI language code (`fr`, `en`, `pt_BR`...).
    pub language: String,
    /// How console mode is entered.
    pub switch_mode: SwitchMode,
    /// Mode used when `lico` is started without `--mode`.
    pub start_mode: StartMode,
    /// Seconds a game gets to close after "quit game" before it is forced to stop.
    pub quit_game_timeout_s: u64,
    /// Seconds a store (Steam) gets to start a game before lico reports a failure.
    pub game_start_timeout_s: u64,
    /// Days a game counts as "recently played" (filters).
    pub recently_played_days: u64,
}

/// Accepted range for `quit_game_timeout_s`.
const QUIT_TIMEOUT_RANGE_S: std::ops::RangeInclusive<u64> = 1..=120;
/// Accepted range for `game_start_timeout_s`.
const START_TIMEOUT_RANGE_S: std::ops::RangeInclusive<u64> = 10..=900;
/// Accepted range for `recently_played_days`.
const RECENT_DAYS_RANGE: std::ops::RangeInclusive<u64> = 1..=365;

impl Default for General {
    fn default() -> Self {
        Self {
            language: "fr".into(),
            switch_mode: SwitchMode::DedicatedSession,
            start_mode: StartMode::Desktop,
            quit_game_timeout_s: 10,
            game_start_timeout_s: 120,
            recently_played_days: 14,
        }
    }
}

impl Section for General {
    const NAME: &'static str = "general";

    fn validate(&self) -> Result<(), String> {
        let (lang, region) = match self.language.split_once('_') {
            Some((l, r)) => (l, Some(r)),
            None => (self.language.as_str(), None),
        };
        let lang_ok = (2..=3).contains(&lang.len()) && lang.chars().all(|c| c.is_ascii_lowercase());
        let region_ok =
            region.is_none_or(|r| r.len() == 2 && r.chars().all(|c| c.is_ascii_uppercase()));
        if !QUIT_TIMEOUT_RANGE_S.contains(&self.quit_game_timeout_s) {
            return Err(format!(
                "`quit_game_timeout_s` must be between {} and {}",
                QUIT_TIMEOUT_RANGE_S.start(),
                QUIT_TIMEOUT_RANGE_S.end()
            ));
        }
        if !START_TIMEOUT_RANGE_S.contains(&self.game_start_timeout_s) {
            return Err(format!(
                "`game_start_timeout_s` must be between {} and {}",
                START_TIMEOUT_RANGE_S.start(),
                START_TIMEOUT_RANGE_S.end()
            ));
        }
        if !RECENT_DAYS_RANGE.contains(&self.recently_played_days) {
            return Err(format!(
                "`recently_played_days` must be between {} and {}",
                RECENT_DAYS_RANGE.start(),
                RECENT_DAYS_RANGE.end()
            ));
        }
        if lang_ok && region_ok {
            Ok(())
        } else {
            Err(format!(
                "language `{}` is not a language code like `fr` or `pt_BR`",
                self.language
            ))
        }
    }
}

/// Console mode switching method (see `stack.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwitchMode {
    /// Dedicated "lico" session through the display manager (default).
    DedicatedSession,
    /// lico fullscreen on top of the desktop.
    Fallback,
}

/// Mode used when no `--mode` is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartMode {
    Console,
    Desktop,
}

/// `[sources.<id>]`: one entry per game source, keyed by source id (`steam`, `heroic` = Epic/GOG/Amazon through Heroic...).
pub type Sources = BTreeMap<String, SourceConfig>;

/// Settings of one game source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SourceConfig {
    /// Whether lico scans and launches games of this source.
    pub enabled: bool,
    /// Optional install root override (auto-detected when absent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            path: None,
        }
    }
}

/// Default `[sources]`: the built-in sources, all enabled.
pub fn default_sources() -> Sources {
    ["steam", "heroic", "emulator", "native"]
        .into_iter()
        .map(|id| (id.to_owned(), SourceConfig::default()))
        .collect()
}

impl Section for Sources {
    const NAME: &'static str = "sources";
}

/// `[emulators]`: where emulator profiles live.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Emulators {
    /// Directory of profile files; default `<config>/emulators`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles_dir: Option<String>,
}

impl Section for Emulators {
    const NAME: &'static str = "emulators";
}

/// `[nas]`: remote backup target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nas {
    pub enabled: bool,
    /// Backend id (`rsync` for now).
    pub backend: String,
    pub host: String,
    pub port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Directory on the NAS where lico stores its data.
    pub remote_path: String,
    /// Private key file; default SSH key when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_key: Option<String>,
}

impl Default for Nas {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: "rsync".into(),
            host: String::new(),
            port: 22,
            user: None,
            remote_path: String::new(),
            ssh_key: None,
        }
    }
}

impl Section for Nas {
    const NAME: &'static str = "nas";

    fn validate(&self) -> Result<(), String> {
        if self.backend.trim().is_empty() {
            return Err("`backend` must not be empty".into());
        }
        if !self.enabled {
            return Ok(());
        }
        if self.host.trim().is_empty() {
            return Err("`host` is required when the NAS is enabled".into());
        }
        if self.remote_path.trim().is_empty() {
            return Err("`remote_path` is required when the NAS is enabled".into());
        }
        if self.port == 0 {
            return Err("`port` must be between 1 and 65535".into());
        }
        Ok(())
    }
}

/// `[metadata]`: API keys of online metadata sources (never stored in the repo) and how often
/// a game is looked up again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetadataKeys {
    /// Days before a game already looked up online is asked again.
    pub retry_days: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steamgriddb_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub igdb_client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub igdb_client_secret: Option<String>,
}

impl Default for MetadataKeys {
    fn default() -> Self {
        Self {
            retry_days: 30,
            steamgriddb_api_key: None,
            igdb_client_id: None,
            igdb_client_secret: None,
        }
    }
}

/// Accepted range for `retry_days`.
const RETRY_DAYS_RANGE: std::ops::RangeInclusive<u64> = 1..=3650;

impl MetadataKeys {
    /// A key, if set and not blank.
    pub fn key(value: &Option<String>) -> Option<&str> {
        value.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
}

impl Section for MetadataKeys {
    const NAME: &'static str = "metadata";

    fn validate(&self) -> Result<(), String> {
        if !RETRY_DAYS_RANGE.contains(&self.retry_days) {
            return Err(format!(
                "`retry_days` must be between {} and {}",
                RETRY_DAYS_RANGE.start(),
                RETRY_DAYS_RANGE.end()
            ));
        }
        let set = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
        if set(&self.igdb_client_id) != set(&self.igdb_client_secret) {
            return Err("IGDB needs both `igdb_client_id` and `igdb_client_secret`".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes() {
        let lang = |l: &str| General {
            language: l.into(),
            ..General::default()
        };
        for ok in ["fr", "en", "pt_BR", "ast"] {
            assert!(lang(ok).validate().is_ok(), "{ok}");
        }
        for bad in ["", "FR", "french", "pt_br", "pt_"] {
            assert!(lang(bad).validate().is_err(), "{bad}");
        }
    }

    #[test]
    fn quit_timeout_range() {
        let quit = |s| General {
            quit_game_timeout_s: s,
            ..General::default()
        };
        assert!(quit(1).validate().is_ok());
        assert!(quit(120).validate().is_ok());
        assert!(quit(0).validate().is_err());
        assert!(quit(121).validate().is_err());
    }

    #[test]
    fn nas_checks_only_when_enabled() {
        let mut nas = Nas::default();
        assert!(nas.validate().is_ok());
        nas.enabled = true;
        assert!(nas.validate().unwrap_err().contains("host"));
        nas.host = "nas.local".into();
        assert!(nas.validate().unwrap_err().contains("remote_path"));
        nas.remote_path = "/volume1/lico".into();
        assert!(nas.validate().is_ok());
        nas.port = 0;
        assert!(nas.validate().is_err());
    }

    #[test]
    fn igdb_keys_go_together() {
        let mut keys = MetadataKeys {
            igdb_client_id: Some("id".into()),
            ..MetadataKeys::default()
        };
        assert!(keys.validate().is_err());
        keys.igdb_client_secret = Some("secret".into());
        assert!(keys.validate().is_ok());
    }
}
