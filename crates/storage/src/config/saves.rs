//! `[saves]` section of `config.toml`: Ludusavi manifest source and refresh age, and the save
//! versions policy (how many kept per game, size limit, folder).
//! Must not do I/O: paths are only stored as written by the user.

use serde::{Deserialize, Serialize};

use super::Section;

/// Where the Ludusavi manifest is downloaded from by default.
pub const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

/// `[saves]`: save location and versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Saves {
    /// Ludusavi manifest URL.
    pub manifest_url: String,
    /// Days before the manifest is downloaded again.
    pub manifest_update_days: u64,
    /// Save versions kept per game (oldest removed first).
    pub keep_versions: u32,
    /// Saves bigger than this (MB) are not versioned automatically.
    pub max_version_mb: u64,
    /// Folder of the save versions (default `<data>/save-versions`).
    pub versions_dir: Option<String>,
}

const UPDATE_DAYS_RANGE: std::ops::RangeInclusive<u64> = 1..=365;
const KEEP_RANGE: std::ops::RangeInclusive<u32> = 1..=100;
const MAX_MB_RANGE: std::ops::RangeInclusive<u64> = 1..=100_000;

impl Default for Saves {
    fn default() -> Self {
        Self {
            manifest_url: MANIFEST_URL.into(),
            manifest_update_days: 7,
            keep_versions: 10,
            max_version_mb: 500,
            versions_dir: None,
        }
    }
}

impl Section for Saves {
    const NAME: &'static str = "saves";

    fn validate(&self) -> Result<(), String> {
        let range = |name: &str, ok: bool, lo: u64, hi: u64| {
            if ok {
                Ok(())
            } else {
                Err(format!("`{name}` must be between {lo} and {hi}"))
            }
        };
        if !self.manifest_url.starts_with("https://") && !self.manifest_url.starts_with("http://") {
            return Err("`manifest_url` must be an http(s) address".into());
        }
        range(
            "manifest_update_days",
            UPDATE_DAYS_RANGE.contains(&self.manifest_update_days),
            *UPDATE_DAYS_RANGE.start(),
            *UPDATE_DAYS_RANGE.end(),
        )?;
        range(
            "keep_versions",
            KEEP_RANGE.contains(&self.keep_versions),
            u64::from(*KEEP_RANGE.start()),
            u64::from(*KEEP_RANGE.end()),
        )?;
        range(
            "max_version_mb",
            MAX_MB_RANGE.contains(&self.max_version_mb),
            *MAX_MB_RANGE.start(),
            *MAX_MB_RANGE.end(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_ranges_checked() {
        assert!(Saves::default().validate().is_ok());
        let bad = [
            Saves {
                keep_versions: 0,
                ..Saves::default()
            },
            Saves {
                manifest_update_days: 0,
                ..Saves::default()
            },
            Saves {
                manifest_url: "ftp://x".into(),
                ..Saves::default()
            },
            Saves {
                max_version_mb: 0,
                ..Saves::default()
            },
        ];
        for s in bad {
            assert!(s.validate().is_err(), "{s:?}");
        }
    }
}
