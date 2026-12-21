//! Save location (Ludusavi manifest + manual paths, manual wins) and save versioning.
//! `manifest` reads the Ludusavi manifest and matches games, `resolve` + `glob` turn rules into
//! existing paths, `versions` makes and restores save versions. Must not talk to the NAS directly (that is the sync crate).

pub mod glob;
pub mod locators;
pub mod manifest;
pub mod resolve;
pub mod service;
pub mod update;
pub mod versions;

pub use locators::{EmulatorLocator, ManifestLocator};
pub use manifest::Manifest;
pub use resolve::{UserDirs, resolve};
pub use service::SaveService;
pub use update::{ManifestFetcher, ManifestFiles, UpdateReport, update};
pub use versions::{Snapshot, VersionError, Versioner};
