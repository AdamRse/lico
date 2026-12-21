//! Artwork part of the game sheet: previews the cover and wide image lico would show, lets the
//! user pick a replacement file (stored as a user override, first in the metadata chain) or go
//! back to the automatic artwork. The console picks changes up at its next start.

use std::path::Path;
use std::sync::Arc;

use lico_core::model::{Artwork, ArtworkKind, Game, GameArt, GameId};
use lico_core::services::ArtworkRepository;
use slint::{ComponentHandle, Image};

use crate::generated::{DesktopWindow, GameSheet};
use crate::library::FilePicker;

/// Display-ready artwork of a game from local sources only (no network): built by the app.
pub type ArtPreview = Arc<dyn Fn(&Game) -> GameArt + Send + Sync>;

/// Sheet status codes set here (see `game-sheet.slint`).
const NOT_AN_IMAGE: i32 = 2;
const NO_DIALOG: i32 = 3;

/// Services of the artwork part.
#[derive(Clone)]
pub struct SheetArt {
    pub artwork: Arc<dyn ArtworkRepository>,
    pub preview: ArtPreview,
    pub picker: Arc<dyn FilePicker>,
}

/// Kind edited by the row index used in the UI (0 cover, 1 wide image).
fn kind(index: i32) -> ArtworkKind {
    if index == 0 {
        ArtworkKind::Cover
    } else {
        ArtworkKind::Hero
    }
}

impl SheetArt {
    /// Fills the previews of `game`.
    pub fn show(&self, ui: &DesktopWindow, game: &Game) {
        let sheet = ui.global::<GameSheet>();
        let art = (self.preview)(game);
        let load = |p: Option<&Path>| {
            p.and_then(|p| Image::load_from_path(p).ok())
                .unwrap_or_default()
        };
        sheet.set_cover(load(art.cover.as_deref()));
        sheet.set_hero(load(art.hero.as_deref()));
        let custom = self.artwork.artwork_overrides(&game.id).unwrap_or_default();
        let has = |k| custom.iter().any(|a: &Artwork| a.kind == k);
        sheet.set_cover_custom(has(ArtworkKind::Cover));
        sheet.set_hero_custom(has(ArtworkKind::Hero));
    }

    /// Opens the file dialog (on a thread), then stores the chosen image and invokes the sheet's
    /// `art-changed` callback on the UI thread.
    pub fn pick(&self, ui: &DesktopWindow, game: GameId, index: i32) {
        let title = ui.global::<GameSheet>().get_pick_image().to_string();
        let this = self.clone();
        let weak = ui.as_weak();
        let picker = Arc::clone(&self.picker);
        let spawned = std::thread::Builder::new()
            .name("lico-file-dialog".into())
            .spawn(move || {
                let result = picker.pick(&title, false, None);
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    let sheet = ui.global::<GameSheet>();
                    match result {
                        Ok(Some(path)) => {
                            // Refuse files the UI cannot show (not an image, broken file).
                            if Image::load_from_path(&path).is_err() {
                                sheet.set_status(NOT_AN_IMAGE);
                                return;
                            }
                            let art = Artwork {
                                kind: kind(index),
                                location: path.to_string_lossy().into_owned(),
                            };
                            match this.artwork.set_artwork_override(&game, &art) {
                                Ok(()) => {
                                    tracing::info!(game = %game, kind = ?art.kind, "artwork replaced");
                                    sheet.invoke_art_changed();
                                }
                                Err(err) => {
                                    sheet.set_status_detail(err.to_string().into());
                                    sheet.set_status(1);
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(err) => {
                            tracing::warn!(err, "no file dialog");
                            sheet.set_status(NO_DIALOG);
                        }
                    }
                });
            });
        if let Err(err) = spawned {
            tracing::error!(%err, "cannot open the file dialog");
        }
    }

    /// Back to the automatic artwork of this kind.
    pub fn reset(&self, game: &GameId, index: i32) -> Result<(), String> {
        self.artwork
            .clear_artwork_override(game, kind(index))
            .map(|_| tracing::info!(game = %game, "artwork reset"))
            .map_err(|e| e.to_string())
    }
}
