//! Sections of `config.toml` besides input: general (language, modes, quit delay), sources,
//! emulators, metadata (`[nas]` lives in `nas.rs`, `[saves]` in `saves.rs`).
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
    /// Seconds without a move before the mouse cursor is hidden in a game (0 = never hidden).
    pub hide_cursor_s: u64,
    /// Days a game counts as "recently played" (filters).
    pub recently_played_days: u64,
    /// Performance power mode while console mode runs.
    pub performance_mode: bool,
}

/// Accepted range for `quit_game_timeout_s`.
const QUIT_TIMEOUT_RANGE_S: std::ops::RangeInclusive<u64> = 1..=120;
/// Accepted range for `game_start_timeout_s`.
const START_TIMEOUT_RANGE_S: std::ops::RangeInclusive<u64> = 10..=900;
/// Longest `hide_cursor_s`.
const HIDE_CURSOR_MAX_S: u64 = 600;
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
            hide_cursor_s: 3,
            recently_played_days: 14,
            performance_mode: true,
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
        if self.hide_cursor_s > HIDE_CURSOR_MAX_S {
            return Err(format!(
                "`hide_cursor_s` must be between 0 and {HIDE_CURSOR_MAX_S}"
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

/// `[metadata]`: API keys of online metadata sources (never stored in the repo) and how often
/// a game is looked up again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetadataKeys {
    /// Days before a game already looked up online is asked again.
    pub retry_days: u64,
    /// Ask the Steam and GOG stores which games play with a gamepad (needs no key).
    pub gamepad_lookup: bool,
    /// Ask the Steam and GOG stores for images and information of store-less games (no key).
    pub store_info: bool,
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
            gamepad_lookup: true,
            store_info: true,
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
