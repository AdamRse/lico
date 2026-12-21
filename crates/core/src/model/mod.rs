//! Domain types: games and sources, labels, tags, smart filters and sort orders, launch specs,
//! play sessions, saves, metadata, store-less (native) game settings, emulator profiles and
//! ROM scanning rules, text helpers.
//! Plain data plus pure business rules; no I/O.

pub mod emulator;
mod filter;
mod game;
mod label;
mod launch;
pub mod media;
pub mod native;
mod play;
pub mod rom;
mod save;
mod save_rule;
mod save_version;
mod tag;
pub mod text;

pub use emulator::{EmulatorProfile, Installed, ProfileCommand, ROM_PLACEHOLDERS};
pub use filter::{SmartFilter, SortOrder};
pub use game::{Game, GameId, SourceId};
pub use label::{Label, LabelKind, LabelSet, label_key};
pub use launch::{CommandTemplate, LaunchSpec, TemplateVars};
pub use media::{Artwork, ArtworkKind, GameArt, Metadata, apply_metadata};
pub use native::{DetectedRunner, NativeGame, RunnerKind, join_args, parse_env, split_args};
pub use play::{Mode, PlaySession, PlayStats};
pub use save::{SaveLocation, SaveOrigin, resolve_save_locations};
pub use save_rule::{GamePlaces, RuleOs, RuleWhen, SaveRule, WinePrefix};
pub use save_version::{SaveVersion, SnapshotKind, VersionReason, to_prune};
pub use tag::{LabelUse, Tag, TagContext, has_tag, label_uses};
