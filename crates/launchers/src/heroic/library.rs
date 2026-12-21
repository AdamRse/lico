//! `HeroicScanner` (implements `LibraryScanner`, one per store): games Heroic installed, from
//! `legendaryConfig/legendary/installed.json` (Epic), `gog_store/installed.json` (GOG) and
//! `nile_config/nile/installed.json` (Amazon), in every Heroic folder (native, Flatpak).
//! DLCs, macOS builds and games whose folder is gone are skipped. Read-only.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lico_core::model::{Game, SourceId};
use lico_core::services::{LibraryScanner, Sourced};
use lico_core::{CoreError, CoreResult};
use serde_json::Value;

use super::Store;
use super::settings::read_json;

/// Attribute: Heroic folder the game was found in (settings and tool login live there).
pub const ATTR_CONFIG: &str = "heroic_config";
/// Attribute: `windows` or `linux`.
pub const ATTR_PLATFORM: &str = "platform";
/// Attribute (Epic): `true` if the game may start without logging in to Epic.
pub const ATTR_CAN_RUN_OFFLINE: &str = "can_run_offline";

/// Lists the installed games of one store.
#[derive(Debug, Clone)]
pub struct HeroicScanner {
    pub store: Store,
    /// Heroic folders to read (missing ones are ignored), e.g. `heroic::default_config_dirs`.
    pub config_dirs: Vec<PathBuf>,
}

impl Sourced for HeroicScanner {
    fn source(&self) -> SourceId {
        self.store.source()
    }
}

impl LibraryScanner for HeroicScanner {
    fn scan(&self) -> CoreResult<Vec<Game>> {
        let mut seen = BTreeSet::new();
        let mut games = Vec::new();
        for dir in existing_dirs(&self.config_dirs) {
            for game in config_games(self.store, &dir)? {
                if seen.insert(game.external_id.clone()) {
                    games.push(game);
                }
            }
        }
        tracing::info!(
            store = self.store.tool(),
            count = games.len(),
            "Heroic games found"
        );
        Ok(games)
    }
}

/// The folders of `dirs` that exist, each once.
fn existing_dirs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    dirs.iter()
        .filter(|d| d.is_dir())
        .filter(|d| seen.insert(std::fs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf())))
        .cloned()
        .collect()
}

/// One installed entry, whatever the store's file format.
#[derive(Debug, Default)]
struct Installed {
    app: String,
    title: Option<String>,
    path: PathBuf,
    platform: String,
    is_dlc: bool,
    can_run_offline: Option<bool>,
}

/// Installed games of `store` in the Heroic folder `dir`. A missing list = no game; an
/// unreadable one is an error (the library keeps its games rather than dropping them).
fn config_games(store: Store, dir: &Path) -> CoreResult<Vec<Game>> {
    let file = dir.join(match store {
        Store::Epic => "legendaryConfig/legendary/installed.json",
        Store::Gog => "gog_store/installed.json",
        Store::Amazon => "nile_config/nile/installed.json",
    });
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let doc = read_json(&file)?;
    let entries = match store {
        Store::Epic => epic_entries(&doc),
        Store::Gog => gog_entries(&doc),
        Store::Amazon => amazon_entries(&doc),
    }
    .ok_or_else(|| CoreError::backend("unexpected Heroic game list", file.display().to_string()))?;
    let titles = cached_titles(store, dir);
    Ok(entries
        .into_iter()
        .filter_map(|entry| to_game(store, dir, entry, &titles))
        .collect())
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).map(str::trim)
}

fn epic_entries(doc: &Value) -> Option<Vec<Installed>> {
    Some(
        doc.as_object()?
            .iter()
            .map(|(key, v)| Installed {
                app: str_of(v, "app_name").unwrap_or(key).to_owned(),
                title: str_of(v, "title").map(String::from),
                path: str_of(v, "install_path").unwrap_or_default().into(),
                platform: str_of(v, "platform").unwrap_or("Windows").to_owned(),
                is_dlc: v.get("is_dlc").and_then(Value::as_bool).unwrap_or(false),
                can_run_offline: v.get("can_run_offline").and_then(Value::as_bool),
            })
            .collect(),
    )
}

fn gog_entries(doc: &Value) -> Option<Vec<Installed>> {
    Some(
        doc.get("installed")?
            .as_array()?
            .iter()
            .map(|v| Installed {
                app: str_of(v, "appName").unwrap_or_default().to_owned(),
                path: str_of(v, "install_path").unwrap_or_default().into(),
                platform: str_of(v, "platform").unwrap_or("windows").to_owned(),
                is_dlc: v.get("is_dlc").and_then(Value::as_bool).unwrap_or(false),
                ..Installed::default()
            })
            .collect(),
    )
}

fn amazon_entries(doc: &Value) -> Option<Vec<Installed>> {
    Some(
        doc.as_array()?
            .iter()
            .map(|v| Installed {
                app: str_of(v, "id").unwrap_or_default().to_owned(),
                path: str_of(v, "path").unwrap_or_default().into(),
                // Amazon only sells Windows builds.
                platform: "windows".into(),
                ..Installed::default()
            })
            .collect(),
    )
}

/// Titles Heroic cached from the store (`store_cache/<runner>_library.json`), by app name.
fn cached_titles(store: Store, dir: &Path) -> Vec<(String, String)> {
    let file = dir.join(format!("store_cache/{}_library.json", store.runner()));
    let Ok(doc) = read_json(&file) else {
        return Vec::new();
    };
    ["library", "games"]
        .iter()
        .filter_map(|k| doc.get(k).and_then(Value::as_array))
        .flatten()
        .filter_map(|g| Some((str_of(g, "app_name")?.into(), str_of(g, "title")?.into())))
        .collect()
}

/// The lico game of an installed entry; `None` for DLCs, macOS builds and missing folders.
fn to_game(
    store: Store,
    dir: &Path,
    entry: Installed,
    titles: &[(String, String)],
) -> Option<Game> {
    let platform = entry.platform.to_ascii_lowercase();
    if entry.app.is_empty() || entry.is_dlc || !matches!(platform.as_str(), "windows" | "linux") {
        return None;
    }
    if !entry.path.is_dir() {
        tracing::warn!(app = entry.app, path = %entry.path.display(), "Heroic game folder missing");
        return None;
    }
    let title = entry
        .title
        .filter(|t| !t.is_empty())
        .or_else(|| {
            titles
                .iter()
                .find(|(app, _)| *app == entry.app)
                .map(|(_, t)| t.clone())
        })
        .or_else(|| gog_info_name(&entry.path, &entry.app))
        .or_else(|| {
            entry
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| entry.app.clone());
    let mut game = Game::new(store.source(), &entry.app, title);
    game.install_dir = Some(entry.path);
    let mut set = |k: &str, v: String| game.attributes.insert(k.to_owned(), v);
    set(ATTR_CONFIG, dir.to_string_lossy().into_owned());
    set(ATTR_PLATFORM, platform);
    if let Some(offline) = entry.can_run_offline {
        set(ATTR_CAN_RUN_OFFLINE, offline.to_string());
    }
    Some(game)
}

/// The `name` of a GOG game's `goggame-<id>.info` file.
fn gog_info_name(install: &Path, app: &str) -> Option<String> {
    let info = read_json(&install.join(format!("goggame-{app}.info"))).ok()?;
    str_of(&info, "name")
        .filter(|n| !n.is_empty())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heroic::fixtures::heroic_tree;

    fn scan(store: Store, dirs: Vec<PathBuf>) -> Vec<Game> {
        HeroicScanner {
            store,
            config_dirs: dirs,
        }
        .scan()
        .unwrap()
    }

    #[test]
    fn scans_epic_games() {
        let tmp = tempfile::tempdir().unwrap();
        let root = heroic_tree(tmp.path());
        // Missing folder and the same folder twice: ignored / read once.
        let games = scan(
            Store::Epic,
            vec![tmp.path().join("none"), root.clone(), root.clone()],
        );
        assert_eq!(games.len(), 1, "DLC and deleted game skipped");
        let alba = &games[0];
        assert_eq!(alba.id.as_str(), "epic:8a0173bbe3ac48ac903f5bc7277e7b4e");
        assert_eq!(alba.title, "Alba - A Wildlife Adventure");
        assert_eq!(
            alba.install_dir,
            Some(tmp.path().join("Games/AlbaAWildlifeAdventusiuFk"))
        );
        assert_eq!(alba.attribute(ATTR_PLATFORM), Some("windows"));
        assert_eq!(alba.attribute(ATTR_CAN_RUN_OFFLINE), Some("true"));
        assert_eq!(
            alba.attribute(ATTR_CONFIG),
            Some(root.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn scans_gog_games_with_titles_from_cache_info_or_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = heroic_tree(tmp.path());
        let games = scan(Store::Gog, vec![root]);
        let got: Vec<(&str, &str, Option<&str>)> = games
            .iter()
            .map(|g| (g.id.as_str(), g.title.as_str(), g.attribute(ATTR_PLATFORM)))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "gog:1207658926",
                    "Desperados: Wanted Dead or Alive",
                    Some("linux")
                ),
                ("gog:2014295976", "IXION", Some("windows")),
                ("gog:1111", "Unknown Title Game", Some("windows")),
            ]
        );
        assert_eq!(games[0].attribute(ATTR_CAN_RUN_OFFLINE), None);
    }

    #[test]
    fn scans_amazon_games() {
        let tmp = tempfile::tempdir().unwrap();
        let root = heroic_tree(tmp.path());
        let games = scan(Store::Amazon, vec![root]);
        assert_eq!(games.len(), 1);
        assert_eq!(
            games[0].id.as_str(),
            "amazon:amzn1.adg.product.2e2c1fd6-26b3-43ae-a327-868104772841"
        );
        assert_eq!(games[0].title, "Calico");
    }

    #[test]
    fn no_heroic_means_no_games_and_broken_lists_are_errors() {
        assert!(scan(Store::Gog, vec![]).is_empty());
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("heroic");
        std::fs::create_dir_all(root.join("gog_store")).unwrap();
        std::fs::write(root.join("gog_store/installed.json"), "{ broken").unwrap();
        let scanner = HeroicScanner {
            store: Store::Gog,
            config_dirs: vec![root.clone()],
        };
        assert!(scanner.scan().is_err());
        std::fs::write(root.join("gog_store/installed.json"), "[]").unwrap();
        assert!(
            scanner.scan().is_err(),
            "a list where an object is expected"
        );
    }
}
