//! `SettingsStore` of the desktop UI and `ConsoleSettings` of the console on top of `config.toml` (comments kept, see
//! `storage::config::set_values`). Must not hold UI logic.

use std::path::PathBuf;

use lico_core::model::setup::ConsoleSetup;
use storage::Secrets;
use storage::config::{self, EditValue};
use storage::config::{Background, MetadataKeys, SwitchMode};
use storage::secrets::NAS_PASSWORD;
use ui_desktop::{ApiKeys, BackgroundSettings, EmergencyExit, NasSettings, SettingsStore};

/// Reads and edits the config file at `file`.
pub struct ConfigSettings {
    pub file: PathBuf,
    /// Encrypted passwords (never in the config file).
    pub secrets: Secrets,
    /// Puts a saved `[background]` into effect; `None` = only written (console, demo, tests).
    pub background: Option<ApplyBackground>,
}

/// Starts or stops what runs in the background (`background::apply`).
pub type ApplyBackground = fn(&Background) -> anyhow::Result<()>;

impl SettingsStore for ConfigSettings {
    fn emergency_exit(&self) -> EmergencyExit {
        let input = config::load_or_init(&self.file).config.input;
        EmergencyExit {
            buttons: input.emergency_exit_gamepad,
            hold_ms: input.emergency_exit_hold_ms,
            keyboard: input.emergency_exit,
        }
    }

    fn set_emergency_exit(&self, buttons: &[String], hold_ms: u64) -> Result<(), String> {
        let hold = i64::try_from(hold_ms).map_err(|e| e.to_string())?;
        config::set_values(
            &self.file,
            "input",
            &[
                (
                    "emergency_exit_gamepad",
                    EditValue::StrList(buttons.to_vec()),
                ),
                ("emergency_exit_hold_ms", EditValue::Int(hold)),
            ],
        )
        .map_err(|e| e.to_string())
    }

    fn api_keys(&self) -> ApiKeys {
        let keys = config::load_or_init(&self.file).config.metadata;
        let text = |v: &Option<String>| MetadataKeys::key(v).unwrap_or_default().to_owned();
        ApiKeys {
            steamgriddb: text(&keys.steamgriddb_api_key),
            igdb_client_id: text(&keys.igdb_client_id),
            igdb_client_secret: text(&keys.igdb_client_secret),
        }
    }

    fn set_api_keys(&self, keys: &ApiKeys) -> Result<(), String> {
        let value = |s: &str| EditValue::Str(s.trim().to_owned());
        config::set_values(
            &self.file,
            "metadata",
            &[
                ("steamgriddb_api_key", value(&keys.steamgriddb)),
                ("igdb_client_id", value(&keys.igdb_client_id)),
                ("igdb_client_secret", value(&keys.igdb_client_secret)),
            ],
        )
        .map_err(|e| e.to_string())
    }

    fn dedicated_session(&self) -> bool {
        config::load_or_init(&self.file).config.general.switch_mode == SwitchMode::DedicatedSession
    }

    fn set_dedicated_session(&self, on: bool) -> Result<(), String> {
        let value = if on { "dedicated-session" } else { "fallback" };
        config::set_values(
            &self.file,
            "general",
            &[("switch_mode", EditValue::Str(value.to_owned()))],
        )
        .map_err(|e| e.to_string())
    }

    fn nas(&self) -> NasSettings {
        let nas = config::load_or_init(&self.file).config.nas;
        NasSettings {
            enabled: nas.enabled,
            backend: nas.protocol().to_owned(),
            host: nas.host.clone(),
            port: nas.port,
            user: config::Nas::text(&nas.user).map(str::to_owned),
            ssh_key: config::Nas::text(&nas.ssh_key).map(str::to_owned),
            path: nas.folder().to_owned(),
            games_dir: nas.games_dir.clone(),
        }
    }

    fn set_nas(&self, s: &NasSettings) -> Result<(), String> {
        let text = |v: &Option<String>| v.clone().map_or(EditValue::Unset, EditValue::Str);
        let port = s
            .port
            .map_or(EditValue::Unset, |p| EditValue::Int(i64::from(p)));
        config::set_values(
            &self.file,
            "nas",
            &[
                ("enabled", EditValue::Bool(s.enabled)),
                ("backend", EditValue::Str(s.backend.clone())),
                ("host", EditValue::Str(s.host.clone())),
                ("port", port),
                ("user", text(&s.user)),
                ("ssh_key", text(&s.ssh_key)),
                ("path", EditValue::Str(s.path.clone())),
                // Former settings, now read as `path`.
                ("remote_path", EditValue::Unset),
                ("saves_path", EditValue::Unset),
                ("library_path", EditValue::Unset),
                ("games_dir", EditValue::Str(s.games_dir.clone())),
            ],
        )
        .map_err(|e| e.to_string())
    }

    fn keep_installers(&self) -> bool {
        config::load_or_init(&self.file).config.nas.keep_installers
    }

    fn set_keep_installers(&self, on: bool) -> Result<(), String> {
        let value = ("keep_installers", EditValue::Bool(on));
        config::set_values(&self.file, "nas", &[value]).map_err(|e| e.to_string())
    }

    fn has_nas_password(&self) -> bool {
        self.secrets.has(NAS_PASSWORD)
    }

    fn set_nas_password(&self, password: Option<&str>) -> Result<(), String> {
        match password {
            Some(password) => self.secrets.set(NAS_PASSWORD, password),
            None => self.secrets.remove(NAS_PASSWORD),
        }
        .map_err(|e| e.to_string())
    }

    fn console_setup(&self) -> ConsoleSetup {
        config::load_or_init(&self.file)
            .config
            .console_setup
            .setup()
    }

    fn set_console_setup(&self, setup: &ConsoleSetup) -> Result<(), String> {
        self.write_setup(setup)
    }

    fn proton_auto(&self) -> bool {
        config::load_or_init(&self.file).config.proton.auto
    }

    fn set_proton_auto(&self, on: bool) -> Result<(), String> {
        config::set_values(&self.file, "proton", &[("auto", EditValue::Bool(on))])
            .map_err(|e| e.to_string())
    }

    fn proton_during_games(&self) -> bool {
        config::load_or_init(&self.file).config.proton.during_games
    }

    fn set_proton_during_games(&self, on: bool) -> Result<(), String> {
        let value = EditValue::Bool(on);
        config::set_values(&self.file, "proton", &[("during_games", value)])
            .map_err(|e| e.to_string())
    }

    fn performance_mode(&self) -> bool {
        config::load_or_init(&self.file)
            .config
            .general
            .performance_mode
    }

    fn set_performance_mode(&self, on: bool) -> Result<(), String> {
        let value = EditValue::Bool(on);
        config::set_values(&self.file, "general", &[("performance_mode", value)])
            .map_err(|e| e.to_string())
    }

    fn background(&self) -> BackgroundSettings {
        let b = config::load_or_init(&self.file).config.background;
        BackgroundSettings {
            start_at_login: b.start_at_login,
            gamepad_start: b.gamepad_start,
            buttons: b.gamepad_buttons,
            hold_ms: b.gamepad_hold_ms,
        }
    }

    fn set_background(&self, s: &BackgroundSettings) -> Result<(), String> {
        let hold = i64::try_from(s.hold_ms).map_err(|e| e.to_string())?;
        config::set_values(
            &self.file,
            "background",
            &[
                ("start_at_login", EditValue::Bool(s.start_at_login)),
                ("gamepad_start", EditValue::Bool(s.gamepad_start)),
                ("gamepad_buttons", EditValue::StrList(s.buttons.clone())),
                ("gamepad_hold_ms", EditValue::Int(hold)),
            ],
        )
        .map_err(|e| e.to_string())?;
        match self.background {
            Some(apply) => apply(&config::load_or_init(&self.file).config.background)
                .map_err(|e| format!("{e:#}")),
            None => Ok(()),
        }
    }
}

impl ConfigSettings {
    fn write_setup(&self, s: &ConsoleSetup) -> Result<(), String> {
        let text = |s: String| EditValue::Str(s);
        config::set_values(
            &self.file,
            "console_setup",
            &[
                ("enabled", EditValue::Bool(s.enabled)),
                ("screens", EditValue::StrList(s.screens.clone())),
                ("main_screen", text(s.main_screen.clone())),
                (
                    "mode",
                    text(s.mode.map_or_else(String::new, |m| m.to_string())),
                ),
                ("sound", text(s.sound.to_string())),
                ("full_volume", EditValue::Bool(s.full_volume)),
            ],
        )
        .map_err(|e| e.to_string())
    }
}

impl ui_console::ConsoleSettings for ConfigSettings {
    fn set_dedicated_session(&self, on: bool) -> Result<(), String> {
        SettingsStore::set_dedicated_session(self, on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigSettings {
            file: dir.path().join("config.toml"),
            secrets: Secrets::new(dir.path().join("secrets")),
            background: None,
        };
        assert_eq!(store.emergency_exit().buttons, vec!["Select", "Start"]);
        store
            .set_emergency_exit(&["LeftTrigger".into(), "RightTrigger".into()], 5000)
            .unwrap();
        let read = store.emergency_exit();
        assert_eq!(read.buttons, vec!["LeftTrigger", "RightTrigger"]);
        assert_eq!(read.hold_ms, 5000);
        let text = std::fs::read_to_string(&store.file).unwrap();
        assert!(text.contains("# Keyboard shortcut that always leaves console mode."));
        assert!(store.proton_auto());
        store.set_proton_auto(false).unwrap();
        assert!(!store.proton_auto());
        assert!(!store.proton_during_games() && store.performance_mode());
        store.set_proton_during_games(true).unwrap();
        store.set_performance_mode(false).unwrap();
        assert!(store.proton_during_games() && !store.performance_mode());
    }

    #[test]
    fn nas_settings_round_trip_and_replace_the_former_name() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigSettings {
            file: dir.path().join("config.toml"),
            secrets: Secrets::new(dir.path().join("secrets")),
            background: None,
        };
        std::fs::write(
            &store.file,
            "[nas]\nenabled = false\nport = 22\nremote_path = \"\"\n",
        )
        .unwrap();
        assert_eq!(store.nas().path, "lico");
        assert_eq!(store.nas().backend, "sftp");
        let wanted = NasSettings {
            enabled: true,
            backend: "rsync".into(),
            host: "nas_famille".into(),
            port: None,
            user: None,
            ssh_key: Some("~/.ssh/key".into()),
            path: "backup/lico".into(),
            games_dir: "~/Games".into(),
        };
        store.set_nas(&wanted).unwrap();
        assert_eq!(store.nas(), wanted);
        assert!(store.keep_installers());
        store.set_keep_installers(false).unwrap();
        assert!(!store.keep_installers());
        let text = std::fs::read_to_string(&store.file).unwrap();
        assert!(
            !text.contains("remote_path") && !text.contains("port"),
            "{text}"
        );
        store.set_nas_password(Some("s3cret")).unwrap();
        assert!(store.has_nas_password());
        let text = std::fs::read_to_string(&store.file).unwrap();
        assert!(!text.contains("s3cret"), "{text}");
        store.set_nas_password(None).unwrap();
        assert!(!store.has_nas_password());
    }

    #[test]
    fn console_setup_round_trips_in_an_older_file() {
        use lico_core::model::setup::{ScreenMode, SoundChoice};
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigSettings {
            file: dir.path().join("config.toml"),
            secrets: Secrets::new(dir.path().join("secrets")),
            background: None,
        };
        std::fs::write(&store.file, "[general]\nlanguage = \"en\"\n").unwrap();
        assert_eq!(store.console_setup(), ConsoleSetup::default());
        let wanted = ConsoleSetup {
            enabled: true,
            screens: vec!["DP-3".into(), "DP-2".into()],
            main_screen: "DP-3".into(),
            mode: ScreenMode::parse("1920x1080@59.94"),
            sound: SoundChoice::Screen("DP-3".into()),
            full_volume: false,
        };
        store.set_console_setup(&wanted).unwrap();
        assert_eq!(store.console_setup(), wanted);
        let no_screen = ConsoleSetup {
            enabled: true,
            ..ConsoleSetup::default()
        };
        assert!(store.set_console_setup(&no_screen).is_err());
    }

    #[test]
    fn background_is_saved_then_applied() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ConfigSettings {
            file: dir.path().join("config.toml"),
            secrets: Secrets::new(dir.path().join("secrets")),
            background: None,
        };
        let mut wanted = store.background();
        assert!(!wanted.start_at_login && !wanted.gamepad_start);
        wanted.gamepad_start = true;
        wanted.buttons = vec!["Mode".into(), "Start".into()];
        store.set_background(&wanted).unwrap();
        assert_eq!(store.background(), wanted);
        store.background = Some(|b| {
            assert!(b.gamepad_start, "applied from the saved file");
            anyhow::bail!("no systemd")
        });
        assert_eq!(store.set_background(&wanted).unwrap_err(), "no systemd");
    }

    #[test]
    fn api_keys_round_trip_and_igdb_needs_both() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigSettings {
            file: dir.path().join("config.toml"),
            secrets: Secrets::new(dir.path().join("secrets")),
            background: None,
        };
        assert_eq!(store.api_keys(), ApiKeys::default());
        let keys = ApiKeys {
            steamgriddb: " abc ".into(),
            ..ApiKeys::default()
        };
        store.set_api_keys(&keys).unwrap();
        assert_eq!(store.api_keys().steamgriddb, "abc");
        let half = ApiKeys {
            igdb_client_id: "id".into(),
            ..ApiKeys::default()
        };
        assert!(store.set_api_keys(&half).is_err());
        assert_eq!(
            store.api_keys().steamgriddb,
            "abc",
            "refused change kept the file"
        );
    }
}
