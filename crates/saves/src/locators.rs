//! `SaveLocator`s besides the manual one (in `storage`): `ManifestLocator` (rules matched from
//! the Ludusavi manifest, expanded with the game's places) and `EmulatorLocator` (the
//! `save_paths` of the profile running a ROM game, with `{rom_name}`/`{rom_dir}` and globs).

use std::path::Path;
use std::sync::Arc;

use lico_core::CoreResult;
use lico_core::model::rom::{self, attr};
use lico_core::model::{Game, SaveLocation, SaveOrigin, SourceId};
use lico_core::services::{EmulatorProfiles, PlacesProvider, SaveLocator, SaveRepository};

use crate::glob;
use crate::resolve::{UserDirs, resolve};

/// Saves from the manifest rules stored for the game.
pub struct ManifestLocator {
    pub repo: Arc<dyn SaveRepository>,
    pub places: Arc<dyn PlacesProvider>,
    pub user: UserDirs,
}

impl SaveLocator for ManifestLocator {
    fn name(&self) -> &str {
        "ludusavi"
    }

    fn locate(&self, game: &Game) -> CoreResult<Vec<SaveLocation>> {
        let rules = self.repo.manifest_rules(&game.id)?;
        if rules.is_empty() {
            return Ok(Vec::new());
        }
        let places = self.places.places(game);
        Ok(resolve(&rules, &places, &self.user)
            .into_iter()
            .map(|path| SaveLocation {
                path,
                origin: SaveOrigin::Manifest,
            })
            .collect())
    }
}

/// Saves of ROM games from their emulator profile.
pub struct EmulatorLocator {
    pub profiles: Arc<dyn EmulatorProfiles>,
    pub home: Option<std::path::PathBuf>,
}

impl SaveLocator for EmulatorLocator {
    fn name(&self) -> &str {
        "emulator"
    }

    fn locate(&self, game: &Game) -> CoreResult<Vec<SaveLocation>> {
        if game.source != SourceId::EMULATOR {
            return Ok(Vec::new());
        }
        let list = self.profiles.load()?;
        // The first profile able to run the game that says where it saves.
        let Some(profile) = rom::emulators_of(game)
            .into_iter()
            .filter_map(|id| list.get(id))
            .find(|p| !p.save_paths.is_empty())
        else {
            return Ok(Vec::new());
        };
        let rom = Path::new(game.attribute(attr::ROM).unwrap_or_default());
        let name = rom
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = rom
            .parent()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut found = Vec::new();
        for template in &profile.save_paths {
            // The template is a glob pattern; only inserted values are escaped.
            let with_home = match (template.strip_prefix('~'), &self.home) {
                (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
                    glob::escape(&home.to_string_lossy()) + rest
                }
                _ => template.clone(),
            };
            let pattern = with_home
                .replace("{rom_name}", &glob::escape(&name))
                .replace("{rom_dir}", &glob::escape(&dir));
            found.extend(glob::expand(&pattern, false));
        }
        Ok(found
            .into_iter()
            .map(|path| SaveLocation {
                path,
                origin: SaveOrigin::EmulatorProfile,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::{EmulatorProfile, GamePlaces, ProfileCommand, SaveRule};
    use lico_core::testing::{MemoryProfiles, MemoryRepos};
    use std::fs;

    struct Places(GamePlaces);

    impl PlacesProvider for Places {
        fn places(&self, _game: &Game) -> GamePlaces {
            self.0.clone()
        }
    }

    #[test]
    fn manifest_locator_expands_stored_rules() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("game/Saves")).unwrap();
        let repo = Arc::new(MemoryRepos::default());
        let game = Game::new(SourceId::NATIVE, "g", "Game");
        let rule = SaveRule {
            path: "<base>/Saves".into(),
            ..Default::default()
        };
        repo.set_manifest_rules(&game.id, "v", &[rule]).unwrap();
        let locator = ManifestLocator {
            repo,
            places: Arc::new(Places(GamePlaces {
                install_dir: Some(dir.path().join("game")),
                ..Default::default()
            })),
            user: UserDirs {
                home: dir.path().into(),
                user: "u".into(),
                xdg_data: dir.path().into(),
                xdg_config: dir.path().into(),
            },
        };
        let found = locator.locate(&game).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, dir.path().join("game/Saves"));
        assert_eq!(found[0].origin, SaveOrigin::Manifest);
        let unknown = Game::new(SourceId::NATIVE, "x", "X");
        assert!(locator.locate(&unknown).unwrap().is_empty());
    }

    #[test]
    fn emulator_locator_uses_the_rom_name() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        fs::create_dir_all(&saves).unwrap();
        for f in ["Zelda (EU).srm", "Zelda (EU).state1", "Mario.srm"] {
            fs::write(saves.join(f), "").unwrap();
        }
        let profile = EmulatorProfile {
            id: "snes".into(),
            name: "SNES".into(),
            platform: String::new(),
            enabled: true,
            extensions: vec!["sfc".into()],
            roms_dir: None,
            command: ProfileCommand::default(),
            vars: Default::default(),
            save_paths: vec!["~/saves/{rom_name}.*".into()],
            bios_dir: None,
        };
        let profiles = MemoryProfiles::default();
        profiles.save(&profile).unwrap();
        let locator = EmulatorLocator {
            profiles: Arc::new(profiles),
            home: Some(dir.path().into()),
        };
        let mut game = Game::new(SourceId::EMULATOR, "snes/Zelda (EU).sfc", "Zelda");
        game.attributes
            .insert(attr::ROM.into(), "/roms/snes/Zelda (EU).sfc".into());
        game.attributes
            .insert(attr::EMULATORS.into(), "snes".into());
        let found: Vec<_> = locator
            .locate(&game)
            .unwrap()
            .into_iter()
            .map(|l| l.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(found, ["Zelda (EU).srm", "Zelda (EU).state1"]);
        // Not a ROM game.
        assert!(
            locator
                .locate(&Game::new(SourceId::NATIVE, "n", "N"))
                .unwrap()
                .is_empty()
        );
    }
}
