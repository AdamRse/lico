//! Heroic's per-game settings (`GamesConfig/<app>.json` over `config.json` defaults): Wine or
//! Proton build, prefix, environment, wrappers, offline mode, language, alternative exe.
//! Only what launching needs; unknown keys are ignored. Read-only.

use std::collections::BTreeMap;
use std::path::Path;

use lico_core::{CoreError, CoreResult};
use serde::Deserialize;
use serde_json::Value;

/// Reads a JSON file.
pub fn read_json(file: &Path) -> CoreResult<Value> {
    let text = std::fs::read_to_string(file)
        .map_err(|e| CoreError::backend(format!("cannot read {}", file.display()), e))?;
    serde_json::from_str(&text)
        .map_err(|e| CoreError::backend(format!("cannot parse {}", file.display()), e))
}

/// Wine/Proton build chosen in Heroic.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WineVersion {
    /// Program: Wine binary, or the `proton` script.
    pub bin: String,
    pub name: String,
    /// `wine`, `proton`, `crossover`, `toolkit`.
    #[serde(rename = "type")]
    pub kind: String,
}

/// An environment variable set in Heroic.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct EnvOption {
    pub key: String,
    pub value: String,
}

/// A wrapper program set in Heroic (put before the game command).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WrapperOption {
    pub exe: String,
    /// Extra arguments, shell-like.
    pub args: String,
}

/// Settings of one game, defaults applied.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GameSettings {
    pub wine_version: WineVersion,
    pub wine_prefix: String,
    /// Heroic's spelling.
    #[serde(rename = "enviromentOptions")]
    pub environment: Vec<EnvOption>,
    #[serde(rename = "wrapperOptions")]
    pub wrappers: Vec<WrapperOption>,
    pub enable_esync: bool,
    pub enable_fsync: bool,
    pub enable_wine_wayland: bool,
    #[serde(rename = "enableHDR")]
    pub enable_hdr: bool,
    pub show_fps: bool,
    pub use_game_mode: bool,
    pub nvidia_prime: bool,
    pub offline_mode: bool,
    /// Game language; empty = Heroic's interface language.
    pub language: String,
    /// Alternative executable to run instead of the store's.
    pub target_exe: String,
    /// Extra game arguments.
    pub launcher_args: String,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            wine_version: WineVersion::default(),
            wine_prefix: String::new(),
            environment: Vec::new(),
            wrappers: Vec::new(),
            // Heroic's own defaults.
            enable_esync: true,
            enable_fsync: true,
            enable_wine_wayland: false,
            enable_hdr: false,
            show_fps: false,
            use_game_mode: false,
            nvidia_prime: false,
            offline_mode: false,
            language: String::new(),
            target_exe: String::new(),
            launcher_args: String::new(),
        }
    }
}

impl GameSettings {
    /// Settings of `app` in the Heroic folder `config_dir`: its `GamesConfig` file over the
    /// defaults of `config.json`. Missing files give defaults (logged).
    pub fn load(config_dir: &Path, app: &str) -> Self {
        let read = |file: &Path| match read_json(file) {
            Ok(v) => Some(v),
            Err(err) => {
                tracing::debug!(%err, "Heroic settings file skipped");
                None
            }
        };
        let config = read(&config_dir.join("config.json"));
        let defaults = config.as_ref().and_then(|c| c.get("defaultSettings"));
        let game_file = read(&config_dir.join("GamesConfig").join(format!("{app}.json")));
        let game = game_file.as_ref().and_then(|g| g.get(app));
        let mut settings = merge(defaults, game);
        if settings.language.trim().is_empty() {
            // Heroic gives its interface language to the game when none is set.
            settings.language = defaults
                .and_then(|d| d.get("language"))
                .or_else(|| config.as_ref().and_then(|c| c.get("language")))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
        }
        settings
    }

    /// Environment variables Heroic derives from the switches, then the user's own (they win).
    pub fn env(&self) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        let mut set = |k: &str, v: &str| {
            env.insert(k.to_owned(), v.to_owned());
        };
        if !self.enable_esync {
            set("PROTON_NO_ESYNC", "1");
        }
        if !self.enable_fsync {
            set("PROTON_NO_FSYNC", "1");
        }
        if self.enable_wine_wayland {
            set("PROTON_ENABLE_WAYLAND", "1");
        }
        if self.enable_hdr {
            set("PROTON_ENABLE_HDR", "1");
        }
        if self.show_fps {
            set("DXVK_HUD", "fps");
        }
        if self.nvidia_prime {
            set("DRI_PRIME", "1");
            set("__NV_PRIME_RENDER_OFFLOAD", "1");
            set("__GLX_VENDOR_LIBRARY_NAME", "nvidia");
        }
        for opt in &self.environment {
            let key = opt.key.trim();
            if !key.is_empty() {
                env.insert(key.to_owned(), opt.value.clone());
            }
        }
        env
    }
}

/// `game` keys over `defaults` keys, then typed (bad values fall back to defaults).
fn merge(defaults: Option<&Value>, game: Option<&Value>) -> GameSettings {
    let mut merged = serde_json::Map::new();
    for layer in [defaults, game].into_iter().flatten() {
        if let Some(obj) = layer.as_object() {
            merged.extend(obj.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
    }
    serde_json::from_value(Value::Object(merged)).unwrap_or_else(|err| {
        tracing::warn!(%err, "Heroic game settings unreadable, defaults used");
        GameSettings::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/heroic");

    #[test]
    fn game_settings_override_defaults() {
        let s = GameSettings::load(Path::new(FIXTURES), "8a0173bbe3ac48ac903f5bc7277e7b4e");
        assert_eq!(s.wine_version.kind, "proton");
        assert_eq!(
            s.wine_version.bin,
            "/heroic/tools/proton/GE-Proton-latest/proton"
        );
        assert_eq!(s.wine_prefix, "/games/Prefixes/Alba - A Wildlife Adventure");
        assert!(s.use_game_mode);
        assert!(!s.enable_fsync);
        assert_eq!(s.language, "fr", "Heroic's interface language");
        assert_eq!(
            s.wrappers,
            [WrapperOption {
                exe: "/usr/bin/mangohud".into(),
                args: "--dlsym".into()
            }]
        );
        let env = s.env();
        assert_eq!(env.get("PROTON_NO_FSYNC").map(String::as_str), Some("1"));
        assert_eq!(env.get("DXVK_HUD").map(String::as_str), Some("fps"));
        assert_eq!(env.get("MY_VAR").map(String::as_str), Some("a b"));
        assert!(!env.contains_key("PROTON_NO_ESYNC"));
    }

    #[test]
    fn missing_game_file_uses_defaults() {
        let s = GameSettings::load(Path::new(FIXTURES), "unknown-app");
        assert_eq!(s.wine_prefix, "/games/Prefixes/default");
        assert_eq!(s.wine_version.name, "GE-Proton-latest");
        let none = GameSettings::load(Path::new("/nonexistent"), "x");
        assert_eq!(none, GameSettings::default());
    }

    #[test]
    fn bad_values_fall_back_to_defaults() {
        let bad: Value = serde_json::json!({"enableEsync": "yes"});
        assert_eq!(merge(None, Some(&bad)), GameSettings::default());
    }
}
