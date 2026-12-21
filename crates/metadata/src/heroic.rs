//! `HeroicCache` (implements `MetadataSource`): artwork of Epic/GOG/Amazon games as listed in
//! Heroic's store caches (`store_cache/<runner>_library.json`: `art_square` = portrait cover,
//! `art_cover` = wide image, `art_logo`). Heroic's own downloaded copy (`images-cache/<sha256 of
//! the URL>`) is used when present, else the URL (downloaded once by the image cache).
//! Read-only; each library file is read once per run.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use lico_core::CoreResult;
use lico_core::model::{Artwork, ArtworkKind, Game, Metadata, SourceId};
use lico_core::services::MetadataSource;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Heroic's artwork.
pub struct HeroicCache {
    /// Heroic config folders (native, Flatpak); missing ones are ignored.
    pub config_dirs: Vec<PathBuf>,
    /// Artwork per source, then per app name (filled on first use).
    loaded: Mutex<BTreeMap<SourceId, BTreeMap<String, Vec<Artwork>>>>,
}

/// Library file and JSON list key per store source.
const LIBRARIES: [(SourceId, &str); 3] = [
    (SourceId::EPIC, "legendary_library.json"),
    (SourceId::GOG, "gog_library.json"),
    (SourceId::AMAZON, "nile_library.json"),
];

/// JSON fields per artwork kind.
const FIELDS: [(ArtworkKind, &str); 3] = [
    (ArtworkKind::Cover, "art_square"),
    (ArtworkKind::Hero, "art_cover"),
    (ArtworkKind::Logo, "art_logo"),
];

impl HeroicCache {
    pub fn new(config_dirs: Vec<PathBuf>) -> Self {
        Self {
            config_dirs,
            loaded: Mutex::new(BTreeMap::new()),
        }
    }

    fn read(&self, file: &str) -> BTreeMap<String, Vec<Artwork>> {
        let mut out = BTreeMap::new();
        for dir in &self.config_dirs {
            let Ok(text) = std::fs::read_to_string(dir.join("store_cache").join(file)) else {
                continue;
            };
            let Ok(doc) = serde_json::from_str::<Value>(&text) else {
                tracing::debug!(file, "unreadable Heroic library cache");
                continue;
            };
            let entries = ["library", "games"]
                .iter()
                .filter_map(|k| doc.get(k).and_then(Value::as_array))
                .flatten();
            for entry in entries {
                let Some(app) = entry.get("app_name").and_then(Value::as_str) else {
                    continue;
                };
                let art: Vec<Artwork> = FIELDS
                    .iter()
                    .filter_map(|(kind, field)| {
                        let url = entry.get(*field)?.as_str()?.trim();
                        url.starts_with("http").then(|| Artwork {
                            kind: *kind,
                            location: self.local_copy(url).unwrap_or_else(|| url.to_owned()),
                        })
                    })
                    .collect();
                if !art.is_empty() {
                    out.entry(app.to_owned()).or_insert(art);
                }
            }
        }
        out
    }

    /// Heroic's downloaded copy of `url`, if any.
    fn local_copy(&self, url: &str) -> Option<String> {
        let name: String = Sha256::digest(url.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        self.config_dirs
            .iter()
            .map(|d| d.join("images-cache").join(&name))
            .find(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned())
    }
}

impl MetadataSource for HeroicCache {
    fn name(&self) -> &str {
        "heroic-cache"
    }

    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        let Some((source, file)) = LIBRARIES.iter().find(|(s, _)| *s == game.source) else {
            return Ok(None);
        };
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        let library = loaded
            .entry(source.clone())
            .or_insert_with(|| self.read(file));
        Ok(library.get(&game.external_id).map(|art| Metadata {
            artwork: art.clone(),
            ..Metadata::default()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_store_cache_and_prefers_downloaded_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("heroic");
        std::fs::create_dir_all(dir.join("store_cache")).unwrap();
        std::fs::create_dir_all(dir.join("images-cache")).unwrap();
        std::fs::write(
            dir.join("store_cache/legendary_library.json"),
            r#"{"library":[{"app_name":"alba","title":"Alba",
                "art_square":"https://cdn/sq.jpg","art_cover":"https://cdn/wide.jpg"}]}"#,
        )
        .unwrap();
        let hash: String = Sha256::digest(b"https://cdn/wide.jpg")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        std::fs::write(dir.join("images-cache").join(&hash), b"img").unwrap();
        let source = HeroicCache::new(vec![tmp.path().join("missing"), dir]);
        let meta = source
            .fetch(&Game::new(SourceId::EPIC, "alba", "Alba"))
            .unwrap()
            .unwrap();
        assert_eq!(meta.artwork(ArtworkKind::Cover), Some("https://cdn/sq.jpg"));
        assert!(meta.artwork(ArtworkKind::Hero).unwrap().ends_with(&hash));
        assert_eq!(
            source
                .fetch(&Game::new(SourceId::EPIC, "other", "x"))
                .unwrap(),
            None
        );
        assert_eq!(
            source
                .fetch(&Game::new(SourceId::STEAM, "alba", "x"))
                .unwrap(),
            None
        );
    }
}
