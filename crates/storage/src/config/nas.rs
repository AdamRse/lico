//! `[nas]` section of `config.toml`: the NAS reached over SSH (host, optional port/user/key so
//! `~/.ssh/config` aliases work as is), lico's one folder there (saves, games, ROMs, emulators;
//! D072), the local folder for games fetched from it, time limit, versions kept.
//! Must not do I/O.

use serde::{Deserialize, Serialize};

use super::Section;

/// lico's folder on the NAS when none is set (relative = where the NAS user lands).
pub const DEFAULT_NAS_PATH: &str = "lico";

/// Works with an account limited to one folder, which rsync often refuses (D073).
const DEFAULT_PROTOCOL: &str = "sftp";

/// `[nas]`: remote backup target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nas {
    pub enabled: bool,
    /// Backend id: `sftp`, `rsync` or `folder` (`host` = where the share is mounted).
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
    /// lico's folder on the NAS (relative = where the NAS user lands; empty =
    /// `DEFAULT_NAS_PATH`).
    pub path: String,
    /// Former saves folder (0.9), read by `folder` until the settings are saved again.
    #[serde(alias = "remote_path", skip_serializing)]
    pub saves_path: Option<String>,
    /// Former folder of games, ROMs and emulators (0.9), same.
    #[serde(skip_serializing)]
    pub library_path: Option<String>,
    /// Folder of this PC where store-less games are put (from GOG's installers or the NAS).
    pub games_dir: String,
    /// Whether a copy of the games installed from a file is proposed to be kept on the NAS.
    pub keep_installers: bool,
    /// Seconds without any answer before a connection or transfer is given up.
    pub timeout_secs: u64,
    /// Save versions kept per game on the NAS (the oldest are deleted).
    pub keep_versions: u32,
}

impl Default for Nas {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: DEFAULT_PROTOCOL.into(),
            host: String::new(),
            port: None,
            user: None,
            ssh_key: None,
            path: DEFAULT_NAS_PATH.into(),
            saves_path: None,
            library_path: None,
            games_dir: "~/Games".into(),
            keep_installers: true,
            timeout_secs: 15,
            keep_versions: 30,
        }
    }
}

impl Nas {
    /// Backend to use. Every config written by 0.9 says `rsync`, even without a NAS: it only
    /// counts once a host is set.
    pub fn protocol(&self) -> &str {
        match self.host.trim() {
            "" => DEFAULT_PROTOCOL,
            _ => self.backend.trim(),
        }
    }

    /// lico's folder on the NAS. A config of 0.9 had two: the one of games and ROMs is kept
    /// (saves can be sent again, those may exist only there), else the parent of `saves`.
    pub fn folder(&self) -> &str {
        let path = self.path.trim();
        if !path.is_empty() && path != DEFAULT_NAS_PATH {
            return path;
        }
        if let Some(library) = Self::text(&self.library_path) {
            return library;
        }
        match Self::text(&self.saves_path) {
            Some(saves) => match saves.trim_end_matches('/').strip_suffix("/saves") {
                Some("") => "/",
                Some(parent) => parent,
                None => saves,
            },
            None => DEFAULT_NAS_PATH,
        }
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
    fn protocol_of_an_unused_config_is_the_default() {
        let protocol = |text: &str| toml::from_str::<Nas>(text).unwrap().protocol().to_owned();
        assert_eq!(protocol("backend = \"rsync\"\nhost = \"\""), "sftp");
        assert_eq!(protocol("backend = \"rsync\"\nhost = \"din\""), "rsync");
        assert_eq!(protocol("host = \"din\""), "sftp");
    }

    #[test]
    fn folder_falls_back_and_reads_the_former_settings() {
        let folder = |text: &str| toml::from_str::<Nas>(text).unwrap().folder().to_owned();
        assert_eq!(folder(""), "lico");
        assert_eq!(folder("path = \" \""), "lico");
        assert_eq!(folder("path = \"/lico\""), "/lico");
        assert_eq!(
            folder("saves_path = \"lico/saves\"\nlibrary_path = \"\""),
            "lico"
        );
        assert_eq!(folder("saves_path = \"/volume1/x/saves/\""), "/volume1/x");
        assert_eq!(folder("saves_path = \"/saves\""), "/");
        assert_eq!(folder("remote_path = \"backup\""), "backup");
        assert_eq!(
            folder("saves_path = \"lico/saves\"\nlibrary_path = \"/volume1/games\""),
            "/volume1/games"
        );
        assert_eq!(folder("path = \"/a\"\nsaves_path = \"/b/saves\""), "/a");
        assert_eq!(Nas::text(&Some("  ".into())), None);
    }
}
