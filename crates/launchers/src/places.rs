//! `StorePlaces` (implements `PlacesProvider`): where each game lives for save location, with the
//! same knowledge the launchers use. Steam: install folder, the Steam installation holding
//! `userdata`, Proton prefix `steamapps/compatdata/<appid>/pfx`. Heroic: the Wine/Proton prefix
//! of its settings. Store-less: the chosen or default prefix. Read-only.

use std::path::{Path, PathBuf};

use lico_core::model::native::{NativeGame, attr};
use lico_core::model::{Game, GamePlaces, RunnerKind, SourceId, WinePrefix};
use lico_core::services::PlacesProvider;

use crate::heroic::library::{ATTR_CONFIG, ATTR_PLATFORM};
use crate::heroic::settings::GameSettings;

/// Windows user of Proton prefixes.
const PROTON_USER: &str = "steamuser";

/// Places of every source.
pub struct StorePlaces {
    /// Steam installation (with `userdata`), if any.
    pub steam_root: Option<PathBuf>,
    /// Default prefixes of store-less games (`<data>/prefixes`).
    pub prefixes: PathBuf,
    /// Linux user name (Wine prefixes use it).
    pub user: String,
}

impl PlacesProvider for StorePlaces {
    fn places(&self, game: &Game) -> GamePlaces {
        let mut places = GamePlaces {
            install_dir: game.install_dir.clone(),
            ..Default::default()
        };
        let source = &game.source;
        if *source == SourceId::STEAM {
            places.store = Some("steam".into());
            places.store_root = self.steam_root.clone();
            places.prefix = game
                .install_dir
                .as_deref()
                .and_then(steam_library)
                .map(|lib| {
                    lib.join("steamapps/compatdata")
                        .join(&game.external_id)
                        .join("pfx")
                })
                .filter(|pfx| pfx.is_dir())
                .map(|pfx| proton_prefix(&pfx));
        } else if [SourceId::EPIC, SourceId::GOG, SourceId::AMAZON].contains(source) {
            places.store = Some(source.as_str().to_owned());
            places.prefix = self.heroic_prefix(game);
        } else if *source == SourceId::NATIVE {
            places.store = game.attribute(attr::GOG_ID).map(|_| "gog".to_owned());
            places.prefix = self.native_prefix(game);
        }
        places
    }
}

impl StorePlaces {
    fn wine_prefix(&self, prefix: &Path) -> WinePrefix {
        WinePrefix {
            drive_c: prefix.join("drive_c"),
            user: self.user.clone(),
        }
    }

    fn heroic_prefix(&self, game: &Game) -> Option<WinePrefix> {
        if game.attribute(ATTR_PLATFORM) != Some("windows") {
            return None;
        }
        let config = Path::new(game.attribute(ATTR_CONFIG)?);
        let settings = GameSettings::load(config, &game.external_id);
        let prefix = PathBuf::from(settings.wine_prefix.trim());
        if prefix.as_os_str().is_empty() {
            return None;
        }
        Some(if settings.wine_version.kind == "proton" {
            proton_prefix(&prefix.join("pfx"))
        } else {
            self.wine_prefix(&prefix)
        })
    }

    fn native_prefix(&self, game: &Game) -> Option<WinePrefix> {
        let native = NativeGame::from_game(game);
        let prefix = native
            .prefix
            .map(PathBuf::from)
            .unwrap_or_else(|| self.prefixes.join(&game.external_id));
        match native.runner {
            RunnerKind::Native => None,
            RunnerKind::Wine => Some(self.wine_prefix(&prefix)),
            RunnerKind::Proton => Some(proton_prefix(&prefix.join("pfx"))),
        }
    }
}

/// A Proton `pfx` folder.
fn proton_prefix(pfx: &Path) -> WinePrefix {
    WinePrefix {
        drive_c: pfx.join("drive_c"),
        user: PROTON_USER.into(),
    }
}

/// The library folder of a Steam game installed in `<library>/steamapps/common/<dir>`.
fn steam_library(install: &Path) -> Option<&Path> {
    let common = install.parent()?;
    let steamapps = common.parent()?;
    (common.file_name()? == "common" && steamapps.file_name()? == "steamapps")
        .then(|| steamapps.parent())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn places(root: &Path) -> StorePlaces {
        StorePlaces {
            steam_root: Some(root.join("steam")),
            prefixes: root.join("prefixes"),
            user: "adam".into(),
        }
    }

    #[test]
    fn steam_game_with_and_without_proton() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let lib = root.join("games/SteamLibrary");
        fs::create_dir_all(lib.join("steamapps/compatdata/620/pfx")).unwrap();
        let mut game = Game::new(SourceId::STEAM, "620", "Portal 2");
        game.install_dir = Some(lib.join("steamapps/common/Portal 2"));
        let got = places(root).places(&game);
        assert_eq!(got.store.as_deref(), Some("steam"));
        assert_eq!(got.store_root, Some(root.join("steam")));
        assert_eq!(
            got.prefix,
            Some(WinePrefix {
                drive_c: lib.join("steamapps/compatdata/620/pfx/drive_c"),
                user: "steamuser".into()
            })
        );
        // Native Linux game: no compatdata folder.
        let mut linux = Game::new(SourceId::STEAM, "570", "Dota 2");
        linux.install_dir = Some(lib.join("steamapps/common/dota 2 beta"));
        assert_eq!(places(root).places(&linux).prefix, None);
    }

    #[test]
    fn heroic_prefix_from_settings() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("heroic");
        fs::create_dir_all(config.join("GamesConfig")).unwrap();
        fs::write(
            config.join("GamesConfig/app1.json"),
            r#"{"app1": {"winePrefix": "/games/Prefixes/A", "wineVersion": {"type": "proton", "bin": "/p/proton", "name": "GE"}}}"#,
        )
        .unwrap();
        fs::write(
            config.join("GamesConfig/app2.json"),
            r#"{"app2": {"winePrefix": "/games/Prefixes/B", "wineVersion": {"type": "wine", "bin": "/usr/bin/wine", "name": "Wine"}}}"#,
        )
        .unwrap();
        let game = |app: &str, platform: &str| {
            let mut g = Game::new(SourceId::EPIC, app, app);
            g.attributes
                .insert(ATTR_CONFIG.into(), config.to_string_lossy().into_owned());
            g.attributes.insert(ATTR_PLATFORM.into(), platform.into());
            g
        };
        let p = places(dir.path());
        assert_eq!(
            p.places(&game("app1", "windows")).prefix.unwrap().drive_c,
            PathBuf::from("/games/Prefixes/A/pfx/drive_c")
        );
        let wine = p.places(&game("app2", "windows")).prefix.unwrap();
        assert_eq!(wine.drive_c, PathBuf::from("/games/Prefixes/B/drive_c"));
        assert_eq!(wine.user, "adam");
        assert_eq!(p.places(&game("app2", "linux")).prefix, None);
        assert_eq!(
            p.places(&game("app1", "windows")).store.as_deref(),
            Some("epic")
        );
    }

    #[test]
    fn store_less_prefixes() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        let mut game = Game::new(SourceId::NATIVE, "my-game", "My Game");
        assert_eq!(p.places(&game).prefix, None);
        assert_eq!(p.places(&game).store, None);
        game.attributes.insert(attr::GOG_ID.into(), "12".into());
        assert_eq!(p.places(&game).store.as_deref(), Some("gog"));
        game.attributes.insert(attr::RUNNER.into(), "proton".into());
        assert_eq!(
            p.places(&game).prefix.unwrap().drive_c,
            dir.path().join("prefixes/my-game/pfx/drive_c")
        );
        game.attributes.insert(attr::RUNNER.into(), "wine".into());
        game.attributes
            .insert(attr::PREFIX.into(), "/wine/pfx".into());
        assert_eq!(
            p.places(&game).prefix.unwrap().drive_c,
            PathBuf::from("/wine/pfx/drive_c")
        );
    }
}
