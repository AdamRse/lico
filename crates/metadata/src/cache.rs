//! `ImageCache`: turns an artwork location (local file or URL) into a small JPEG in
//! `~/.cache/lico/artwork`, resized to display size, so the UI only decodes small files.
//! Key = SHA-256 of kind + location (+ size and mtime for local files, so edited files refresh).
//! Files are written once and read many times; the folder is disposable.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::imageops::FilterType;
use lico_core::model::ArtworkKind;
use lico_core::{CoreError, CoreResult};
use sha2::{Digest, Sha256};

use crate::http::Http;

/// Largest size (width, height) kept per artwork kind; images are only shrunk, ratio kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplaySizes {
    pub cover: (u32, u32),
    pub hero: (u32, u32),
}

impl Default for DisplaySizes {
    /// Cover: 1.5× the 1080p grid card (sharp when focused and on the game page; each decoded
    /// cover costs ~0.5 MB of memory, so not more).
    /// Hero: wide enough for a 1080p screen background (Steam heroes are 3840×1240 at most).
    fn default() -> Self {
        Self {
            cover: (300, 450),
            hero: (1920, 620),
        }
    }
}

/// Resized artwork files.
pub struct ImageCache {
    pub dir: PathBuf,
    pub http: Arc<dyn Http>,
    pub sizes: DisplaySizes,
}

/// JPEG quality of cached files (visually lossless at display size, ~5× smaller than PNG).
const QUALITY: u8 = 85;

impl ImageCache {
    /// The cached file for `location`, created on first use (download or read, decode, resize).
    pub fn get(&self, kind: ArtworkKind, location: &str) -> CoreResult<PathBuf> {
        let target = self.dir.join(format!("{}.jpg", self.key(kind, location)));
        if target.is_file() {
            return Ok(target);
        }
        let bytes = self.load(location)?;
        let img = image::load_from_memory(&bytes)
            .map_err(|e| CoreError::backend(format!("cannot decode {location}"), e))?;
        let (w, h) = self.bounds(kind);
        let img = if img.width() > w || img.height() > h {
            img.resize(w, h, FilterType::CatmullRom)
        } else {
            img
        };
        let mut out = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY);
        img.to_rgb8()
            .write_with_encoder(encoder)
            .map_err(|e| CoreError::backend("cannot encode artwork", e))?;
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| CoreError::backend(format!("cannot create {}", self.dir.display()), e))?;
        // Write then rename: a crash never leaves a half file the next start would trust.
        let tmp = target.with_extension("part");
        std::fs::write(&tmp, &out)
            .and_then(|()| std::fs::rename(&tmp, &target))
            .map_err(|e| CoreError::backend(format!("cannot write {}", target.display()), e))?;
        Ok(target)
    }

    /// The cached file for `location` if it was already made (no I/O besides one `stat`).
    pub fn cached(&self, kind: ArtworkKind, location: &str) -> Option<PathBuf> {
        let target = self.dir.join(format!("{}.jpg", self.key(kind, location)));
        target.is_file().then_some(target)
    }

    fn bounds(&self, kind: ArtworkKind) -> (u32, u32) {
        match kind {
            ArtworkKind::Hero => self.sizes.hero,
            _ => self.sizes.cover,
        }
    }

    fn key(&self, kind: ArtworkKind, location: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(format!("{kind:?}\n{location}\n{:?}", self.bounds(kind)));
        if let Ok(meta) = std::fs::metadata(local_path(location)) {
            let stamp = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos());
            hash.update(format!("\n{}\n{stamp:?}", meta.len()));
        }
        hash.finalize()
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn load(&self, location: &str) -> CoreResult<Vec<u8>> {
        if is_remote(location) {
            let resp = self
                .http
                .get(location, &[])
                .map_err(|e| CoreError::backend(format!("cannot download {location}"), e))?;
            if !resp.ok() {
                return Err(CoreError::backend(
                    format!("cannot download {location}"),
                    std::io::Error::other(format!("HTTP {}", resp.status)),
                ));
            }
            return Ok(resp.body);
        }
        std::fs::read(local_path(location))
            .map_err(|e| CoreError::backend(format!("cannot read {location}"), e))
    }
}

/// Whether `location` is a URL (else a local path).
pub fn is_remote(location: &str) -> bool {
    location.starts_with("https://") || location.starts_with("http://")
}

fn local_path(location: &str) -> &Path {
    Path::new(location.strip_prefix("file://").unwrap_or(location))
}

/// Encodes a test image (for tests of this crate).
#[cfg(test)]
pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(width, height, image::Rgb([10, 200, 30]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHttp;

    fn cache(dir: &Path, http: Arc<FakeHttp>) -> ImageCache {
        ImageCache {
            dir: dir.join("artwork"),
            http,
            sizes: DisplaySizes {
                cover: (40, 60),
                hero: (100, 30),
            },
        }
    }

    #[test]
    fn local_file_is_resized_once() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("big.png");
        std::fs::write(&src, png(400, 600)).unwrap();
        let http = Arc::new(FakeHttp::default());
        let cache = cache(tmp.path(), http);
        let out = cache
            .get(ArtworkKind::Cover, src.to_str().unwrap())
            .unwrap();
        let img = image::open(&out).unwrap();
        assert_eq!((img.width(), img.height()), (40, 60));
        let again = cache
            .get(ArtworkKind::Cover, src.to_str().unwrap())
            .unwrap();
        assert_eq!(out, again);
    }

    #[test]
    fn url_is_downloaded_and_small_images_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let http = Arc::new(FakeHttp::default());
        http.answer("https://cdn/x.png", 200, png(50, 20));
        let cache = cache(tmp.path(), http.clone());
        let out = cache.get(ArtworkKind::Hero, "https://cdn/x.png").unwrap();
        let img = image::open(&out).unwrap();
        assert_eq!((img.width(), img.height()), (50, 20));
        cache.get(ArtworkKind::Hero, "https://cdn/x.png").unwrap();
        assert_eq!(http.calls().len(), 1, "second call served from the cache");
    }

    #[test]
    fn errors_are_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let http = Arc::new(FakeHttp::default());
        http.answer("https://cdn/404", 404, Vec::new());
        http.answer("https://cdn/junk", 200, b"not an image".to_vec());
        let cache = cache(tmp.path(), http);
        assert!(cache.get(ArtworkKind::Cover, "https://cdn/404").is_err());
        assert!(cache.get(ArtworkKind::Cover, "https://cdn/junk").is_err());
        assert!(cache.get(ArtworkKind::Cover, "/missing.png").is_err());
    }
}
