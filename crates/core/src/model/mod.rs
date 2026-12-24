//! Domain types: games and sources, labels, tags, smart filters and sort orders, launch specs,
//! play sessions, saves and their NAS state, metadata, gamepad support, screens and sound of the console, store-less (native) game settings, titles guessed from files, games already known, emulator profiles and
//! ROM scanning rules, GE-Proton build rules, dates, text helpers.
//! Plain data plus pure business rules; no I/O.

mod backup;
pub mod date;
pub mod emulator;
pub mod file_stamp;
mod filter;
mod game;
pub mod gamepad;
mod label;
mod launch;
pub mod media;
mod nas_item;
mod nas_sync;
pub mod native;
mod play;
pub mod programs;
pub mod proton;
pub mod release;
pub mod rom;
mod save;
mod save_rule;
mod save_version;
pub mod setup;
mod tag;
pub mod text;
pub mod title;
pub mod twin;

pub use backup::{
    BackupConflict, BackupFile, BackupPlan, ConflictReason, plan_archive, plan_installers,
    replace_archive, replace_installers,
};
pub use emulator::{EmulatorProfile, Installed, ProfileCommand, ROM_PLACEHOLDERS};
pub use file_stamp::{Age, Comparison, FileStamp, age};
pub use filter::{SmartFilter, SortOrder};
pub use game::{Game, GameId, SourceId};
pub use gamepad::{GamepadSupport, PlayWith};
pub use label::{Label, LabelKind, LabelSet, label_key};
pub use launch::{CommandTemplate, LaunchSpec, TemplateVars};
pub use media::{Artwork, ArtworkKind, GameArt, Metadata, apply_metadata};
pub use nas_item::{Direction, InstalledGame, ItemKind, LibraryItem, Place};
pub use nas_sync::{GameSync, SyncState, archive_time, foreign_versions};
pub use native::{DetectedRunner, NativeGame, RunnerKind, join_args, parse_env, split_args};
pub use play::{Mode, PlaySession, PlayStats};
pub use save::{SaveLocation, SaveOrigin, resolve_save_locations};
pub use save_rule::{GamePlaces, RuleOs, RuleWhen, SaveRule, WinePrefix};
pub use save_version::{SaveVersion, SnapshotKind, VersionReason, to_prune};
pub use tag::{LabelUse, Tag, TagContext, has_tag, label_uses};
