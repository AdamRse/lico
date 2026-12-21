//! Save path rules from the Ludusavi manifest (`SaveRule`: path template with placeholders like
//! `<base>` or `<winAppData>`, tags, conditions) and where a game lives on this PC
//! (`GamePlaces`: install folder, store root, Wine prefix) to turn rules into real paths.
//! Rules are stored one per line (`SaveRule::to_line`), so storage needs no JSON.

use std::path::PathBuf;

/// Operating system a rule is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleOs {
    Windows,
    Linux,
    Mac,
    /// DOS, or anything else lico never runs natively.
    Other,
}

impl RuleOs {
    /// From the manifest name (`windows`, `linux`, `mac`, `dos`...).
    pub fn parse(name: &str) -> Self {
        match name {
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            "mac" => Self::Mac,
            _ => Self::Other,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Mac => "mac",
            Self::Other => "other",
        }
    }
}

/// One condition of a rule: it applies on this OS and/or for this store (`None` = any).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RuleWhen {
    pub os: Option<RuleOs>,
    /// Store name as in the manifest (`steam`, `epic`, `gog`...).
    pub store: Option<String>,
}

/// A save (or config) location of a game in the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaveRule {
    /// Path template with placeholders and glob patterns (`<base>/Saves/*.sav`).
    pub path: String,
    /// `save`, `config`... (empty = untagged).
    pub tags: Vec<String>,
    /// The rule applies when any condition matches; empty = always.
    pub when: Vec<RuleWhen>,
}

impl SaveRule {
    /// One line: `path<TAB>tags,comma,separated<TAB>os/store;os/store`.
    pub fn to_line(&self) -> String {
        let when: Vec<String> = self
            .when
            .iter()
            .map(|w| {
                format!(
                    "{}/{}",
                    w.os.map_or("", RuleOs::as_str),
                    w.store.as_deref().unwrap_or_default()
                )
            })
            .collect();
        format!("{}\t{}\t{}", self.path, self.tags.join(","), when.join(";"))
    }

    /// Reads a line written by `to_line` (`None` if it has no path).
    pub fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.split('\t');
        let path = parts.next().filter(|p| !p.is_empty())?.to_owned();
        let list = |s: Option<&str>, sep: char| -> Vec<String> {
            s.unwrap_or_default()
                .split(sep)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let tags = list(parts.next(), ',');
        let when = list(parts.next(), ';')
            .iter()
            .map(|w| {
                let (os, store) = w.split_once('/').unwrap_or((w, ""));
                RuleWhen {
                    os: (!os.is_empty()).then(|| RuleOs::parse(os)),
                    store: (!store.is_empty()).then(|| store.to_owned()),
                }
            })
            .collect();
        Some(Self { path, tags, when })
    }
}

/// A Wine/Proton prefix where a Windows game keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WinePrefix {
    /// The `drive_c` folder.
    pub drive_c: PathBuf,
    /// Windows user name inside the prefix (`steamuser` with Proton, the Linux user with Wine).
    pub user: String,
}

/// Where a game lives on this PC: what manifest placeholders expand to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GamePlaces {
    /// `<base>`: install folder.
    pub install_dir: Option<PathBuf>,
    /// `<root>`: store folder (Steam: the installation holding `userdata`).
    pub store_root: Option<PathBuf>,
    /// Manifest store name (`steam`, `epic`, `gog`), `None` for store-less games.
    pub store: Option<String>,
    /// Prefix of a Windows game run with Wine/Proton.
    pub prefix: Option<WinePrefix>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_round_trip_through_lines() {
        let rule = SaveRule {
            path: "<base>/Saves/*.celeste".into(),
            tags: vec!["save".into(), "config".into()],
            when: vec![
                RuleWhen {
                    os: Some(RuleOs::Windows),
                    store: None,
                },
                RuleWhen {
                    os: Some(RuleOs::Linux),
                    store: Some("steam".into()),
                },
            ],
        };
        let line = rule.to_line();
        assert_eq!(
            line,
            "<base>/Saves/*.celeste\tsave,config\twindows/;linux/steam"
        );
        assert_eq!(SaveRule::from_line(&line), Some(rule));
        let bare = SaveRule {
            path: "<home>/x".into(),
            ..Default::default()
        };
        assert_eq!(SaveRule::from_line(&bare.to_line()), Some(bare));
        assert_eq!(SaveRule::from_line(""), None);
    }
}
