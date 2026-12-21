//! Emulator profile files (`ProfileFiles`, the `EmulatorProfiles` store): one TOML file per
//! profile in the profiles directory (`<config>/emulators`); the model is core's
//! `EmulatorProfile`. A broken file is skipped and reported; an example (disabled) is written
//! when the folder is created. Ready-made templates are shipped in `templates/emulators`.

use std::path::{Path, PathBuf};

use lico_core::model::EmulatorProfile;
use lico_core::services::{BrokenProfile, EmulatorProfiles, ProfileList};
use lico_core::{CoreError, CoreResult};

use super::ConfigIssue;
use crate::fsutil;

/// Example profile written in a new profiles folder (disabled).
pub const EXAMPLE_PROFILE_TOML: &str = include_str!("example_emulator.toml");
const EXAMPLE_FILE_NAME: &str = "retroarch-snes.toml";

/// `(id, text)` of a template file of `crates/storage/templates/emulators`.
macro_rules! template {
    ($id:literal) => {
        (
            $id,
            include_str!(concat!("../../templates/emulators/", $id, ".toml")),
        )
    };
}

/// Ready-made profiles offered by the desktop UI: (id, file text). Each sets both `program`
/// and `flatpak`; the UI keeps the one installed on the PC.
pub const TEMPLATES: [(&str, &str); 13] = [
    template!("retroarch-nes"),
    template!("retroarch-snes"),
    template!("retroarch-gb"),
    template!("retroarch-gba"),
    template!("retroarch-megadrive"),
    template!("retroarch-n64"),
    template!("retroarch-psx"),
    template!("duckstation"),
    template!("pcsx2"),
    template!("dolphin-gamecube"),
    template!("dolphin-wii"),
    template!("ppsspp"),
    template!("melonds"),
];

/// The shipped templates, parsed (ids set).
pub fn templates() -> Vec<EmulatorProfile> {
    TEMPLATES
        .iter()
        .filter_map(|(id, text)| match parse_profile(text, id) {
            Ok(p) => Some(p),
            Err(err) => {
                tracing::error!(id, err, "broken built-in template");
                None
            }
        })
        .collect()
}

/// Profiles stored as `<dir>/<id>.toml`.
#[derive(Debug, Clone)]
pub struct ProfileFiles {
    pub dir: PathBuf,
}

impl EmulatorProfiles for ProfileFiles {
    fn load(&self) -> CoreResult<ProfileList> {
        let loaded = load_or_init_profiles(&self.dir);
        let broken = loaded
            .issues
            .into_iter()
            .map(|i| BrokenProfile {
                file: i
                    .file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                message: i.message,
            })
            .collect();
        Ok(ProfileList {
            profiles: loaded.profiles,
            broken,
        })
    }

    fn save(&self, profile: &EmulatorProfile) -> CoreResult<()> {
        profile
            .validate()
            .map_err(|reason| CoreError::Unsupported {
                game: profile.id.clone(),
                reason,
            })?;
        let text = toml::to_string(profile)
            .map_err(|e| CoreError::backend("cannot write the emulator profile", e))?;
        fsutil::write_atomic(&self.file(&profile.id)?, text.as_bytes())
            .map_err(|e| CoreError::backend("cannot save the emulator profile", e))
    }

    fn delete(&self, id: &str) -> CoreResult<()> {
        match std::fs::remove_file(self.file(id)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(CoreError::backend("cannot delete the emulator profile", e)),
        }
    }
}

impl ProfileFiles {
    /// The file of profile `id`; ids are file stems, never paths.
    fn file(&self, id: &str) -> CoreResult<PathBuf> {
        if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
            return Err(CoreError::Unsupported {
                game: id.to_owned(),
                reason: "invalid profile id".into(),
            });
        }
        Ok(self.dir.join(format!("{id}.toml")))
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
    let id = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    parse_profile(&text, &id)
}

/// Parses and validates a profile text; `id` is set on the result.
pub fn parse_profile(text: &str, id: &str) -> Result<EmulatorProfile, String> {
    let mut profile: EmulatorProfile = toml::from_str(text).map_err(|e| e.message().to_owned())?;
    profile.validate()?;
    profile.id = id.to_owned();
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

    #[test]
    fn example_is_valid_and_disabled() {
        let p = parse_profile(EXAMPLE_PROFILE_TOML, "x").unwrap();
        assert!(!p.enabled);
        assert_eq!(p.extensions, vec!["sfc", "smc"]);
        assert_eq!(p.platform, "Super Nintendo");
    }

    #[test]
    fn every_template_is_valid_with_both_install_kinds() {
        let all = templates();
        assert_eq!(all.len(), TEMPLATES.len());
        for p in all {
            assert!(p.enabled, "{}", p.id);
            assert!(!p.command.program.is_empty(), "{}", p.id);
            assert!(p.flatpak().is_some(), "{}", p.id);
            assert!(
                p.command.args.iter().any(|a| a.contains("{rom}")),
                "{}",
                p.id
            );
            assert!(!p.platform.is_empty() && p.roms_dir.is_some(), "{}", p.id);
        }
    }

    #[test]
    fn enabled_defaults_to_true() {
        let p = parse_profile(
            "name = \"X\"\nextensions = [\"iso\"]\n[command]\nprogram = \"x\"\n",
            "x",
        )
        .unwrap();
        assert!(p.enabled);
    }

    #[test]
    fn saves_reloads_and_deletes() {
        let tmp = tempfile::tempdir().unwrap();
        let files = ProfileFiles {
            dir: tmp.path().to_path_buf(),
        };
        let mut p = templates().remove(1);
        p.id = "my-snes".into();
        p.command.env.insert("K".into(), "V".into());
        p.save_paths.push("~/saves".into());
        files.save(&p).unwrap();
        let list = files.load().unwrap();
        assert_eq!(list.get("my-snes"), Some(&p));
        files.delete("my-snes").unwrap();
        files.delete("my-snes").unwrap();
        assert!(files.load().unwrap().get("my-snes").is_none());

        assert!(files.delete("../x").is_err());
        p.name.clear();
        assert!(files.save(&p).is_err(), "invalid profiles are refused");
    }
}
