//! `[proton]` section of `config.toml` (`Proton`): whether lico manages GE-Proton builds by
//! itself, and how careful it is (age of a build, time between changes, size of the copies).
//! Must not hold the rules themselves: they are in core `model::proton`.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use super::Section;

/// Where GE-Proton builds are published.
pub const RELEASES_URL: &str =
    "https://api.github.com/repos/GloriousEggroll/proton-ge-custom/releases";

const AGE_RANGE: RangeInclusive<u64> = 0..=90;
const CHANGE_RANGE: RangeInclusive<u64> = 1..=365;
const COPY_RANGE: RangeInclusive<u64> = 1..=1_000_000;

/// `[proton]`: GE-Proton builds for Heroic games.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Proton {
    /// Download new builds and use them.
    pub auto: bool,
    /// Also download while a game runs.
    pub during_games: bool,
    /// Days a build must have been out.
    pub min_age_days: u64,
    /// Days between two changes of build.
    pub change_every_days: u64,
    /// Bigger prefixes are not copied before a change.
    pub max_prefix_copy_mb: u64,
    /// GitHub API address of the releases.
    pub releases_url: String,
}

impl Default for Proton {
    fn default() -> Self {
        Self {
            auto: true,
            during_games: false,
            min_age_days: 7,
            change_every_days: 30,
            max_prefix_copy_mb: 5_000,
            releases_url: RELEASES_URL.into(),
        }
    }
}

impl Section for Proton {
    const NAME: &'static str = "proton";

    fn validate(&self) -> Result<(), String> {
        for (name, value, range) in [
            ("min_age_days", self.min_age_days, AGE_RANGE),
            ("change_every_days", self.change_every_days, CHANGE_RANGE),
            ("max_prefix_copy_mb", self.max_prefix_copy_mb, COPY_RANGE),
        ] {
            if !range.contains(&value) {
                return Err(format!(
                    "`{name}` must be between {} and {}",
                    range.start(),
                    range.end()
                ));
            }
        }
        let url = &self.releases_url;
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err("`releases_url` must be an http(s) address".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_ranges_checked() {
        let ok = Proton::default();
        assert!(ok.validate().is_ok() && ok.auto);
        for bad in [
            Proton {
                min_age_days: 91,
                ..ok.clone()
            },
            Proton {
                change_every_days: 0,
                ..ok.clone()
            },
            Proton {
                max_prefix_copy_mb: 0,
                ..ok.clone()
            },
            Proton {
                releases_url: "file:///x".into(),
                ..ok.clone()
            },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
    }
}
