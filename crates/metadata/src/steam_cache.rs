//! `SteamCache` (implements `MetadataSource`): artwork Steam already downloaded for its games.
//! Order: images the user set in Steam (`userdata/*/config/grid`) win over Steam's library cache
//! (`appcache/librarycache/<appid>/…`, with the older flat `<appid>_…` names as fallback).
//! Read-only, local files only; games of other sources get `None`.

use std::path::{Path, PathBuf};

use lico_core::CoreResult;
use lico_core::model::{Artwork, ArtworkKind, Game, Metadata, SourceId};
use lico_core::services::MetadataSource;

/// Steam's local artwork.
#[derive(Debug, Clone)]
pub struct SteamCache {
    /// Steam folders (native, Flatpak); missing ones are ignored.
    pub roots: Vec<PathBuf>,
}

/// File names in `librarycache/<appid>/` (any sub-folder) per kind, best first.
const CACHE_NAMES: &[(ArtworkKind, &[&str])] = &[
    (
        ArtworkKind::Cover,
        &[
            "library_600x900_2x.jpg",
            "library_600x900.jpg",
            "library_capsule.jpg",
        ],
    ),
    (
        ArtworkKind::Hero,
        &["library_hero_2x.jpg", "library_hero.jpg"],
    ),
    (ArtworkKind::Logo, &["logo_2x.png", "logo.png"]),
];

impl MetadataSource for SteamCache {
    fn name(&self) -> &str {
        "steam-cache"
    }

    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        if game.source != SourceId::STEAM {
            return Ok(None);
        }
        let appid = game.external_id.as_str();
        let mut found = Metadata::default();
        for root in &self.roots {
            for art in user_grid(root, appid)
                .into_iter()
                .chain(library_cache(root, appid))
            {
                found.fill_from(Metadata {
                    artwork: vec![art],
                    ..Metadata::default()
                });
            }
        }
        Ok((!found.artwork.is_empty()).then_some(found))
    }
}

fn artwork(kind: ArtworkKind, path: &Path) -> Artwork {
    Artwork {
        kind,
        location: path.to_string_lossy().into_owned(),
    }
}

/// Custom images chosen in Steam: `<appid>p` cover, `<appid>_hero`, `<appid>_logo`, `<appid>_icon`.
fn user_grid(root: &Path, appid: &str) -> Vec<Artwork> {
    let Ok(users) = std::fs::read_dir(root.join("userdata")) else {
        return Vec::new();
    };
    let grids: Vec<PathBuf> = users
        .flatten()
        .map(|u| u.path().join("config/grid"))
        .filter(|g| g.is_dir())
        .collect();
    let mut out = Vec::new();
    for (kind, suffix) in [
        (ArtworkKind::Cover, "p"),
        (ArtworkKind::Hero, "_hero"),
        (ArtworkKind::Logo, "_logo"),
        (ArtworkKind::Icon, "_icon"),
    ] {
        let hit = grids.iter().find_map(|grid| {
            ["png", "jpg", "jpeg", "webp"]
                .iter()
                .map(|ext| grid.join(format!("{appid}{suffix}.{ext}")))
                .find(|p| p.is_file())
        });
        if let Some(path) = hit {
            out.push(artwork(kind, &path));
        }
    }
    out
}

/// Images of Steam's library cache.
fn library_cache(root: &Path, appid: &str) -> Vec<Artwork> {
    let cache = root.join("appcache/librarycache");
    let dir = cache.join(appid);
    // Current layout: files directly in `<appid>/` or in hashed sub-folders.
    let mut files = list_files(&dir);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for sub in entries.flatten().filter(|e| e.path().is_dir()) {
            files.extend(list_files(&sub.path()));
        }
    }
    let mut out = Vec::new();
    for (kind, names) in CACHE_NAMES {
        let hit = names.iter().find_map(|name| {
            files
                .iter()
                .find(|f| f.file_name().is_some_and(|n| n == *name))
                .cloned()
                // Older layout: `<appid>_library_600x900.jpg`, `<appid>_logo.png`...
                .or_else(|| Some(cache.join(format!("{appid}_{name}"))).filter(|p| p.is_file()))
        });
        if let Some(path) = hit {
            out.push(artwork(*kind, &path));
        }
    }
    // The icon is the `<sha1>.jpg` file directly in `<appid>/`.
    let icon = list_files(&dir).into_iter().find(|f| {
        f.extension().is_some_and(|e| e == "jpg")
            && f.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    });
    let icon =
        icon.or_else(|| Some(cache.join(format!("{appid}_icon.jpg"))).filter(|p| p.is_file()));
    if let Some(path) = icon {
        out.push(artwork(ArtworkKind::Icon, &path));
    }
    out
}

/// Regular files of `dir`, sorted (stable results).
fn list_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"img").unwrap();
    }

    fn portal() -> Game {
        Game::new(SourceId::STEAM, "620", "Portal 2")
    }

    #[test]
    fn finds_cache_images_in_hashed_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Steam");
        let dir = root.join("appcache/librarycache/620");
        let icon = format!("{}.jpg", "a".repeat(40));
        for f in [
            "8b21/library_600x900.jpg",
            "64c8/library_hero.jpg",
            "64c8/library_hero_blur.jpg",
            "logo.png",
            icon.as_str(),
        ] {
            touch(&dir.join(f));
        }
        let source = SteamCache {
            roots: vec![tmp.path().join("missing"), root],
        };
        let meta = source.fetch(&portal()).unwrap().unwrap();
        let at = |k| meta.artwork(k).unwrap().to_owned();
        assert!(at(ArtworkKind::Cover).ends_with("8b21/library_600x900.jpg"));
        assert!(at(ArtworkKind::Hero).ends_with("64c8/library_hero.jpg"));
        assert!(at(ArtworkKind::Logo).ends_with("620/logo.png"));
        assert!(at(ArtworkKind::Icon).ends_with(&icon));
    }

    #[test]
    fn user_grid_wins_and_old_layout_is_read() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        touch(&root.join("userdata/123/config/grid/620p.png"));
        touch(&root.join("appcache/librarycache/620_library_600x900.jpg"));
        touch(&root.join("appcache/librarycache/620_library_hero.jpg"));
        let meta = SteamCache { roots: vec![root] }
            .fetch(&portal())
            .unwrap()
            .unwrap();
        assert!(
            meta.artwork(ArtworkKind::Cover)
                .unwrap()
                .ends_with("grid/620p.png")
        );
        assert!(
            meta.artwork(ArtworkKind::Hero)
                .unwrap()
                .ends_with("620_library_hero.jpg")
        );
        assert_eq!(meta.artwork(ArtworkKind::Logo), None);
    }

    #[test]
    fn other_sources_and_unknown_games_get_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let source = SteamCache {
            roots: vec![tmp.path().to_path_buf()],
        };
        assert_eq!(source.fetch(&portal()).unwrap(), None);
        let native = Game::new(SourceId::NATIVE, "620", "x");
        assert_eq!(source.fetch(&native).unwrap(), None);
    }
}
