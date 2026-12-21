//! `SteamScanner` (implements `LibraryScanner`): installed Steam games of every Steam folder
//! (native and Flatpak), from `steamapps/libraryfolders.vdf` and `appmanifest_*.acf`.
//! Tools (Proton, Steam Linux Runtime, Steamworks redistributables) are skipped.
//! Read-only: never writes into Steam folders.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lico_core::model::{Game, SourceId};
use lico_core::services::{LibraryScanner, Sourced};
use lico_core::{CoreError, CoreResult};

use super::vdf::{self, Vdf};

/// `StateFlags` bit set when the game is fully installed (also set during updates).
const FULLY_INSTALLED: u32 = 4;

/// Tools without a `toolmanifest.vdf`: Steamworks Common Redistributables.
const TOOL_APPIDS: &[&str] = &["228980"];

/// Lists installed Steam games.
#[derive(Debug, Clone)]
pub struct SteamScanner {
    /// Steam folders to read (missing ones are ignored), e.g. `runners::default_steam_roots`.
    pub roots: Vec<PathBuf>,
}

impl Sourced for SteamScanner {
    fn source(&self) -> SourceId {
        SourceId::STEAM
    }
}

impl LibraryScanner for SteamScanner {
    fn scan(&self) -> CoreResult<Vec<Game>> {
        let mut seen = BTreeSet::new();
        let mut games = Vec::new();
        for folder in library_folders(&self.roots) {
            for game in folder_games(&folder) {
                // The same library can be reached through two roots: keep the first.
                if seen.insert(game.external_id.clone()) {
                    games.push(game);
                }
            }
        }
        tracing::info!(count = games.len(), "Steam games found");
        Ok(games)
    }
}

/// Library folders of all `roots` (the roots themselves included), each listed once.
pub fn library_folders(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut folders = Vec::new();
    for root in roots.iter().filter(|r| r.join("steamapps").is_dir()) {
        let mut candidates = vec![root.clone()];
        let file = root.join("steamapps/libraryfolders.vdf");
        match read_vdf(&file) {
            Ok(doc) => candidates.extend(paths_in_libraryfolders(&doc)),
            Err(err) => tracing::warn!(%err, "Steam library list unreadable"),
        }
        for folder in candidates {
            let key = std::fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone());
            if folder.join("steamapps").is_dir() && seen.insert(key) {
                folders.push(folder);
            }
        }
    }
    folders
}

/// The `path` of each entry of a parsed `libraryfolders.vdf`.
fn paths_in_libraryfolders(doc: &Vdf) -> Vec<PathBuf> {
    doc.get("libraryfolders")
        .map(Vdf::entries)
        .unwrap_or_default()
        .iter()
        .filter_map(|(_, entry)| entry.str("path"))
        .map(PathBuf::from)
        .collect()
}

/// Installed games of one library folder; unreadable manifests are logged and skipped.
fn folder_games(folder: &Path) -> Vec<Game> {
    let steamapps = folder.join("steamapps");
    let Ok(entries) = std::fs::read_dir(&steamapps) else {
        return Vec::new();
    };
    let mut manifests: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("appmanifest_") && n.ends_with(".acf"))
        })
        .collect();
    manifests.sort();
    manifests
        .iter()
        .filter_map(|file| match read_vdf(file) {
            Ok(doc) => manifest_game(&doc, &steamapps),
            Err(err) => {
                tracing::warn!(%err, "Steam game manifest unreadable");
                None
            }
        })
        .collect()
}

/// The game described by a parsed `appmanifest_*.acf`, `None` if it is a tool or not installed.
fn manifest_game(doc: &Vdf, steamapps: &Path) -> Option<Game> {
    let app = doc.get("AppState")?;
    let appid = app.str("appid")?.trim();
    let name = app.str("name").unwrap_or(appid).trim();
    let installdir = app.str("installdir")?;
    let flags: u32 = app.str("StateFlags")?.trim().parse().ok()?;
    if appid.is_empty() || flags & FULLY_INSTALLED == 0 {
        return None;
    }
    let dir = steamapps.join("common").join(installdir);
    if TOOL_APPIDS.contains(&appid) || dir.join("toolmanifest.vdf").is_file() {
        return None;
    }
    let mut game = Game::new(SourceId::STEAM, appid, name);
    game.install_dir = Some(dir);
    Some(game)
}

fn read_vdf(file: &Path) -> CoreResult<Vdf> {
    let text = std::fs::read_to_string(file)
        .map_err(|e| CoreError::backend(format!("cannot read {}", file.display()), e))?;
    vdf::parse(&text).map_err(|e| CoreError::backend(format!("cannot parse {}", file.display()), e))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/steam");

    fn copy(fixture: &str, to: &Path) {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        let text = std::fs::read_to_string(Path::new(FIXTURES).join(fixture)).unwrap();
        std::fs::write(to, text).unwrap();
    }

    /// Root with two libraries: the root itself and `<tmp>/library2` (path patched in).
    fn steam_tree(tmp: &Path) -> PathBuf {
        let root = tmp.join("Steam");
        let apps = root.join("steamapps");
        let lib2 = tmp.join("library2/steamapps");
        copy("appmanifest_620.acf", &apps.join("appmanifest_620.acf"));
        copy(
            "appmanifest_1493710.acf",
            &apps.join("appmanifest_1493710.acf"),
        );
        copy(
            "appmanifest_228980.acf",
            &apps.join("appmanifest_228980.acf"),
        );
        copy("appmanifest_400.acf", &apps.join("appmanifest_400.acf"));
        copy(
            "appmanifest_1086940.acf",
            &lib2.join("appmanifest_1086940.acf"),
        );
        std::fs::write(apps.join("appmanifest_999.acf"), "\"AppState\" {").unwrap();
        let tool = apps.join("common/Proton - Experimental/toolmanifest.vdf");
        copy("toolmanifest.vdf", &tool);
        let list = std::fs::read_to_string(Path::new(FIXTURES).join("libraryfolders.vdf"))
            .unwrap()
            .replace("@ROOT@", &root.to_string_lossy())
            .replace("@LIB2@", &tmp.join("library2").to_string_lossy());
        std::fs::write(apps.join("libraryfolders.vdf"), list).unwrap();
        root
    }

    #[test]
    fn scans_installed_games_of_all_libraries() {
        let tmp = tempfile::tempdir().unwrap();
        let root = steam_tree(tmp.path());
        // Same root twice through a symlink, plus a missing one: no duplicates.
        std::os::unix::fs::symlink(&root, tmp.path().join("link")).unwrap();
        let scanner = SteamScanner {
            roots: vec![
                tmp.path().join("missing"),
                root.clone(),
                tmp.path().join("link"),
            ],
        };
        let games = scanner.scan().unwrap();
        let ids: Vec<(&str, &str)> = games
            .iter()
            .map(|g| (g.external_id.as_str(), g.title.as_str()))
            .collect();
        // 1493710 = Proton (toolmanifest), 228980 = redistributables, 400 = not installed,
        // 999 = broken manifest.
        assert_eq!(
            ids,
            vec![("620", "Portal 2"), ("1086940", "Baldur's Gate 3")]
        );
        assert_eq!(games[0].id.as_str(), "steam:620");
        assert_eq!(
            games[0].install_dir,
            Some(root.join("steamapps/common/Portal 2"))
        );
        assert_eq!(
            games[1].install_dir,
            Some(tmp.path().join("library2/steamapps/common/Baldurs Gate 3"))
        );
    }

    #[test]
    fn missing_library_list_still_reads_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = steam_tree(tmp.path());
        std::fs::remove_file(root.join("steamapps/libraryfolders.vdf")).unwrap();
        let games = SteamScanner { roots: vec![root] }.scan().unwrap();
        assert_eq!(games.len(), 1);
        assert!(SteamScanner { roots: vec![] }.scan().unwrap().is_empty());
    }
}
