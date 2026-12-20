//! Emulator profiles: one TOML file per emulator in the profiles directory (`<config>/emulators`).
//! A profile = templated command (`{rom}`...), ROM extensions, ROM folder, save paths. Nothing hardcoded.
//! A broken file is skipped and reported; an example (disabled) is written when the folder is created.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lico_core::model::CommandTemplate;
use serde::{Deserialize, Serialize};

use super::ConfigIssue;
use crate::fsutil;

/// Placeholders always available in a profile command, filled per ROM by the launcher.
pub const ROM_PLACEHOLDERS: [&str; 3] = ["rom", "rom_dir", "rom_name"];

/// Example profile written in a new profiles folder (disabled).
pub const EXAMPLE_PROFILE_TOML: &str = include_str!("example_emulator.toml");
const EXAMPLE_FILE_NAME: &str = "retroarch-snes.toml";

/// One emulator profile as written in its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmulatorProfile {
    /// File name without `.toml`; set at load time, not written in the file.
    #[serde(skip)]
    pub id: String,
    /// Name shown in the UI.
    pub name: String,
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    /// ROM file extensions handled, without dot (`sfc`, `smc`).
    pub extensions: Vec<String>,
    /// Folder scanned for ROMs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roms_dir: Option<String>,
    pub command: ProfileCommand,
    /// Extra placeholders usable in the command (`core = "..."` gives `{core}`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, String>,
    /// Where the emulator writes saves (used by save management).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub save_paths: Vec<String>,
}

fn enabled_default() -> bool {
    true
}

/// `[command]` of a profile; mirrors core's `CommandTemplate`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileCommand {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
}

impl EmulatorProfile {
    /// The command as a core template (placeholders: `ROM_PLACEHOLDERS` + `vars`).
    pub fn command_template(&self) -> CommandTemplate {
        let c = &self.command;
        CommandTemplate {
            program: c.program.clone(),
            args: c.args.clone(),
            env: c.env.clone(),
            working_dir: c.working_dir.clone(),
        }
    }

    /// Checks name, extensions, vars and the command placeholders.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("`name` must not be empty".into());
        }
        if self.extensions.is_empty() {
            return Err("`extensions` needs at least one extension".into());
        }
        if let Some(bad) = self
            .extensions
            .iter()
            .find(|e| e.is_empty() || e.starts_with('.') || e.contains(['/', ' ']))
        {
            return Err(format!("extension `{bad}` must look like `sfc` (no dot)"));
        }
        if let Some(clash) = self
            .vars
            .keys()
            .find(|k| ROM_PLACEHOLDERS.contains(&k.as_str()))
        {
            return Err(format!(
                "`vars.{clash}` is reserved, filled by lico for each ROM"
            ));
        }
        let mut known: Vec<&str> = ROM_PLACEHOLDERS.to_vec();
        known.extend(self.vars.keys().map(String::as_str));
        self.command_template()
            .validate(&known)
            .map_err(|e| format!("`command`: {e}"))
    }
}

/// Profiles found in a folder, sorted by id, plus the files that were skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedProfiles {
    pub profiles: Vec<EmulatorProfile>,
    pub issues: Vec<ConfigIssue>,
}

/// Loads every `*.toml` of `dir`; creates `dir` with the example profile if it does not exist.
/// Deleting the example later does not bring it back.
pub fn load_or_init_profiles(dir: &Path) -> LoadedProfiles {
    let mut loaded = LoadedProfiles::default();
    if !dir.exists() {
        tracing::info!(dir = %dir.display(), "creating emulator profiles folder with an example");
        if let Err(e) = fsutil::write_atomic(
            &dir.join(EXAMPLE_FILE_NAME),
            EXAMPLE_PROFILE_TOML.as_bytes(),
        ) {
            loaded.issues.push(file_issue(dir, e.to_string()));
        }
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            loaded
                .issues
                .push(file_issue(dir, format!("cannot list the folder: {e}")));
            return log(loaded);
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    for file in files {
        match load_profile(&file) {
            Ok(profile) => loaded.profiles.push(profile),
            Err(message) => loaded.issues.push(file_issue(&file, message)),
        }
    }
    log(loaded)
}

/// Loads and validates one profile file.
pub fn load_profile(file: &Path) -> Result<EmulatorProfile, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read the file: {e}"))?;
    let mut profile: EmulatorProfile = toml::from_str(&text).map_err(|e| e.message().to_owned())?;
    profile.validate()?;
    profile.id = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(profile)
}

fn file_issue(file: &Path, message: String) -> ConfigIssue {
    ConfigIssue {
        file: file.to_path_buf(),
        section: None,
        message,
    }
}

fn log(loaded: LoadedProfiles) -> LoadedProfiles {
    for i in &loaded.issues {
        tracing::warn!("emulator profile skipped: {i}");
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> EmulatorProfile {
        toml::from_str(EXAMPLE_PROFILE_TOML).unwrap()
    }

    #[test]
    fn example_is_valid_and_disabled() {
        let p = example();
        assert!(p.validate().is_ok());
        assert!(!p.enabled);
        assert_eq!(p.extensions, vec!["sfc", "smc"]);
    }

    #[test]
    fn template_renders_with_vars_and_rom() {
        let p = example();
        let mut vars = p.vars.clone();
        vars.insert("rom".into(), "/roms/My Game.sfc".into());
        let spec = p.command_template().render(&vars).unwrap();
        assert_eq!(spec.program, "retroarch");
        assert_eq!(
            spec.args.last().map(String::as_str),
            Some("/roms/My Game.sfc")
        );
    }

    #[test]
    fn validation_errors() {
        let check = |edit: fn(&mut EmulatorProfile), needle: &str| {
            let mut p = example();
            edit(&mut p);
            let err = p.validate().unwrap_err();
            assert!(err.contains(needle), "{err}");
        };
        check(|p| p.name = " ".into(), "name");
        check(|p| p.extensions.clear(), "extensions");
        check(|p| p.extensions = vec![".sfc".into()], "no dot");
        check(
            |p| {
                p.vars.insert("rom".into(), "x".into());
            },
            "reserved",
        );
        check(|p| p.command.args.push("{bios}".into()), "bios");
    }

    #[test]
    fn enabled_defaults_to_true() {
        let p: EmulatorProfile =
            toml::from_str("name = \"X\"\nextensions = [\"iso\"]\n[command]\nprogram = \"x\"\n")
                .unwrap();
        assert!(p.enabled);
    }
}
