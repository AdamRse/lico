//! Reading and writing `config.toml`: lenient section-by-section parsing, default file creation, save.
//! Never fails: every problem becomes a `ConfigIssue` (logged) and defaults are used instead.
//! Must not validate fields itself: each section's `validate` does.

use std::path::Path;

use super::{CONFIG_VERSION, Config, ConfigIssue, DEFAULT_CONFIG_TOML, LoadedConfig, Section};
use crate::error::StorageResult;
use crate::fsutil;

/// Loads `path`; writes the commented default file first if it does not exist.
pub fn load_or_init(path: &Path) -> LoadedConfig {
    let loaded = match std::fs::read_to_string(path) {
        Ok(text) => parse(&text, path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!(path = %path.display(), "no config file, writing the default one");
            let mut loaded = LoadedConfig::default();
            if let Err(e) = fsutil::write_atomic(path, DEFAULT_CONFIG_TOML.as_bytes()) {
                loaded.issues.push(issue(path, None, e.to_string()));
            }
            loaded
        }
        Err(e) => LoadedConfig {
            config: Config::default(),
            issues: vec![issue(path, None, format!("cannot read the file: {e}"))],
        },
    };
    for i in &loaded.issues {
        tracing::warn!("config problem, defaults used instead: {i}");
    }
    loaded
}

/// Parses config text; `file` is only used in issue messages.
pub fn parse(text: &str, file: &Path) -> LoadedConfig {
    let mut loaded = LoadedConfig::default();
    let table: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => {
            loaded.issues.push(issue(
                file,
                None,
                format!("invalid TOML, whole file ignored: {e}"),
            ));
            return loaded;
        }
    };
    let issues = &mut loaded.issues;
    let cfg = &mut loaded.config;
    for (key, value) in table {
        match key.as_str() {
            "config_version" => check_version(&value, file, issues),
            "general" => cfg.general = section(value, file, issues),
            "input" => cfg.input = section(value, file, issues),
            "sources" => cfg.sources = section(value, file, issues),
            "emulators" => cfg.emulators = section(value, file, issues),
            "nas" => cfg.nas = section(value, file, issues),
            "metadata" => cfg.metadata = section(value, file, issues),
            "proton" => cfg.proton = section(value, file, issues),
            "saves" => cfg.saves = section(value, file, issues),
            "console_setup" => cfg.console_setup = section(value, file, issues),
            "background" => cfg.background = section(value, file, issues),
            "ambience" => cfg.ambience = section(value, file, issues),
            _ => issues.push(issue(file, Some(&key), "unknown section, ignored".into())),
        }
    }
    loaded
}

/// Writes `config` to `path` (atomically). Comments of the existing file are not kept.
pub fn save(config: &Config, path: &Path) -> StorageResult<()> {
    let text = toml::to_string_pretty(config)?;
    fsutil::write_atomic(path, text.as_bytes())
}

/// Deserializes and validates one section; defaults on any error.
fn section<T: Section>(value: toml::Value, file: &Path, issues: &mut Vec<ConfigIssue>) -> T {
    let parsed = value
        .try_into::<T>()
        .map_err(|e| e.message().to_owned())
        .and_then(|s| s.validate().map(|()| s));
    parsed.unwrap_or_else(|message| {
        issues.push(issue(file, Some(T::NAME), message));
        T::default()
    })
}

fn check_version(value: &toml::Value, file: &Path, issues: &mut Vec<ConfigIssue>) {
    let message = match value.as_integer() {
        Some(v) if v == i64::from(CONFIG_VERSION) => return,
        Some(v) if v > i64::from(CONFIG_VERSION) => format!(
            "written by a newer lico (version {v}, this one reads {CONFIG_VERSION}); unknown settings are ignored"
        ),
        _ => format!("must be {CONFIG_VERSION}"),
    };
    issues.push(issue(file, Some("config_version"), message));
}

fn issue(file: &Path, section: Option<&str>, message: String) -> ConfigIssue {
    ConfigIssue {
        file: file.to_path_buf(),
        section: section.map(str::to_owned),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{StartMode, SwitchMode};

    fn parse_str(text: &str) -> LoadedConfig {
        parse(text, Path::new("config.toml"))
    }

    #[test]
    fn default_file_matches_default_config() {
        let loaded = parse_str(DEFAULT_CONFIG_TOML);
        assert_eq!(loaded.issues, vec![]);
        assert_eq!(loaded.config, Config::default());
    }

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(parse_str(""), LoadedConfig::default());
    }

    #[test]
    fn round_trip_keeps_every_value() {
        let mut cfg = Config::default();
        cfg.general.language = "en".into();
        cfg.general.switch_mode = SwitchMode::Fallback;
        cfg.general.start_mode = StartMode::Console;
        cfg.input.emergency_exit = "Ctrl+Alt+Q".into();
        cfg.input.keyboard.confirm = vec!["KP_Enter".into()];
        cfg.sources.get_mut("steam").unwrap().path = Some("~/.steam".into());
        cfg.sources.get_mut("heroic").unwrap().enabled = false;
        cfg.emulators.profiles_dir = Some("/emus".into());
        cfg.nas.enabled = true;
        cfg.nas.host = "nas.local".into();
        cfg.nas.saves_path = "/volume1/lico".into();
        cfg.nas.port = Some(6032);
        cfg.nas.user = Some("me".into());
        cfg.metadata.steamgriddb_api_key = Some("key".into());
        let text = toml::to_string_pretty(&cfg).unwrap();
        let loaded = parse_str(&text);
        assert_eq!(loaded.issues, vec![], "{text}");
        assert_eq!(loaded.config, cfg);
    }

    #[test]
    fn partial_section_keeps_other_defaults() {
        let loaded = parse_str("[input.gamepad]\nconfirm = [\"North\"]\n");
        assert!(loaded.issues.is_empty());
        let pad = &loaded.config.input.gamepad;
        assert_eq!(pad.confirm, vec!["North"]);
        assert_eq!(pad.back, vec!["East"]);
        assert_eq!(
            loaded.config.input.keyboard.confirm,
            vec!["Return", "Space"]
        );
    }

    #[test]
    fn broken_section_falls_back_alone() {
        let text = "[general]\nlanguage = \"en\"\n\n[nas]\nenabled = true\nhots = \"typo\"\n";
        let loaded = parse_str(text);
        assert_eq!(loaded.config.general.language, "en");
        assert_eq!(loaded.config.nas, crate::config::Nas::default());
        assert_eq!(loaded.issues.len(), 1);
        assert_eq!(loaded.issues[0].section.as_deref(), Some("nas"));
        assert!(loaded.issues[0].message.contains("hots"));
    }

    #[test]
    fn invalid_value_and_failed_validation_are_reported() {
        let loaded = parse_str("[general]\nswitch_mode = \"teleport\"\n[nas]\nenabled = true\n");
        let sections: Vec<_> = loaded.issues.iter().map(|i| i.section.clone()).collect();
        assert_eq!(sections, vec![Some("general".into()), Some("nas".into())]);
        assert_eq!(loaded.config.general, crate::config::General::default());
    }

    #[test]
    fn syntax_error_ignores_whole_file() {
        let loaded = parse_str("[general\nlanguage = \"en\"");
        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.issues.len(), 1);
        assert_eq!(loaded.issues[0].section, None);
    }

    #[test]
    fn unknown_section_and_versions() {
        let loaded = parse_str("config_version = 9\n[colors]\nx = 1\n");
        let sections: Vec<_> = loaded
            .issues
            .iter()
            .filter_map(|i| i.section.clone())
            .collect();
        assert_eq!(sections, vec!["colors", "config_version"]);
        assert!(
            parse_str("config_version = \"1\"").issues[0]
                .message
                .contains("must be")
        );
    }

    #[test]
    fn display_of_issue() {
        let i = issue(Path::new("/c/config.toml"), Some("nas"), "bad".into());
        assert_eq!(i.to_string(), "/c/config.toml [nas]: bad");
    }
}
