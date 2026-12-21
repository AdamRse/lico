//! Domain types: games and sources, labels, launch specs, play sessions, saves, metadata,
//! store-less (native) game settings.
//! Plain data plus pure business rules; no I/O.

mod game;
mod label;
mod launch;
mod media;
pub mod native;
mod play;
mod save;

pub use game::{Game, GameId, SourceId};
pub use label::{Label, LabelKind, LabelSet, label_key};
pub use launch::{CommandTemplate, LaunchSpec, TemplateVars};
pub use media::{Artwork, ArtworkKind, Metadata};
pub use native::{DetectedRunner, NativeGame, RunnerKind, split_args};
pub use play::{Mode, PlaySession, PlayStats};
pub use save::{SaveLocation, SaveOrigin, resolve_save_locations};
