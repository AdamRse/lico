//! `[nas]` section of `config.toml`: the NAS reached over SSH (host, optional port/user/key so
//! `~/.ssh/config` aliases work as is), where saves go (under the SSH user's home by default)
//! and the shared folder for store-less games, ROMs and emulators (plus the local folder for
//! games fetched from it), time limit, versions kept.
//! Must not do I/O.

use serde::{Deserialize, Serialize};

use super::Section;

/// Saves folder on the NAS when none is set (relative = inside the SSH user's home).
pub const DEFAULT_SAVES_PATH: &str = "lico/saves";

/// `[nas]`: remote backup target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nas {
    pub enabled: bool,
    /// Backend id (`rsync` for now).
    pub backend: String,
    /// Host name, address or `~/.ssh/config` alias.
    pub host: String,
    /// SSH port; absent = SSH's own default or `~/.ssh/config`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Private key file; absent = SSH's default keys or `~/.ssh/config`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_key: Option<String>,
    /// Folder of save versions on the NAS (relative = inside the SSH user's home; empty =
    /// `DEFAULT_SAVES_PATH`). `remote_path` is its former name.
    #[serde(alias = "remote_path")]
    pub saves_path: String,
    /// Shared folder for store-less games, ROMs and emulators (empty = those features are off).
    pub library_path: String,
    /// Folder of this PC where store-less games are put (from GOG's installers or the NAS).
    pub games_dir: String,
    /// Seconds without any answer before a connection or transfer is given up.
    pub timeout_secs: u64,
    /// Save versions kept per game on the NAS (the oldest are deleted).
    pub keep_versions: u32,
}

impl Default for Nas {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: "rsync".into(),
            host: String::new(),
            port: None,
            user: None,
            ssh_key: None,
            saves_path: DEFAULT_SAVES_PATH.into(),
            library_path: String::new(),
            games_dir: "~/Games".into(),
            timeout_secs: 15,
            keep_versions: 30,
        }
    }
}

impl Nas {
    /// Saves folder to use (the default when left empty).
    pub fn saves_dir(&self) -> &str {
        match self.saves_path.trim() {
            "" => DEFAULT_SAVES_PATH,
            path => path,
        }
    }

    /// Shared library folder, `None` when not set.
    pub fn library_dir(&self) -> Option<&str> {
        Some(self.library_path.trim()).filter(|p| !p.is_empty())
    }

    /// An optional text setting, `None` when absent or blank.
    pub fn text(value: &Option<String>) -> Option<&str> {
        value.as_deref().map(str::trim).filter(|v| !v.is_empty())
    }
}

impl Section for Nas {
    const NAME: &'static str = "nas";

    fn validate(&self) -> Result<(), String> {
        if self.backend.trim().is_empty() {
            return Err("`backend` must not be empty".into());
        }
        if self.port == Some(0) {
            return Err("`port` must be between 1 and 65535".into());
        }
        if !(1..=600).contains(&self.timeout_secs) {
            return Err("`timeout_secs` must be between 1 and 600".into());
        }
        if self.keep_versions == 0 {
            return Err("`keep_versions` must be at least 1".into());
        }
        if self.enabled && self.host.trim().is_empty() {
            return Err("`host` is required when the NAS is enabled".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_needed_only_when_enabled_and_limits_checked() {
        let mut nas = Nas::default();
        assert!(nas.validate().is_ok());
        nas.enabled = true;
        assert!(nas.validate().unwrap_err().contains("host"));
        nas.host = "din".into();
        assert!(nas.validate().is_ok());
        nas.port = Some(0);
        assert!(nas.validate().is_err());
        nas.port = Some(6032);
        nas.timeout_secs = 0;
        assert!(nas.validate().is_err());
        nas.timeout_secs = 15;
        nas.keep_versions = 0;
        assert!(nas.validate().is_err());
    }

    #[test]
    fn empty_folders_fall_back() {
        let mut nas = Nas {
            saves_path: " ".into(),
            ..Nas::default()
        };
        assert_eq!(nas.saves_dir(), DEFAULT_SAVES_PATH);
        assert_eq!(nas.library_dir(), None);
        nas.library_path = "/volume1/jeux".into();
        assert_eq!(nas.library_dir(), Some("/volume1/jeux"));
        assert_eq!(Nas::text(&Some("  ".into())), None);
    }

    #[test]
    fn former_remote_path_name_is_read() {
        let nas: Nas = toml::from_str("remote_path = \"backup\"\nport = 22\n").unwrap();
        assert_eq!(nas.saves_path, "backup");
        assert_eq!(nas.port, Some(22));
    }
}
