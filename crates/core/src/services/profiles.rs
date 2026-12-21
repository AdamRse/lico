//! `EmulatorProfiles`: where emulator profiles are kept (one TOML file each, in `storage`).
//! Read by the ROM scanner and launcher, edited by the desktop UI.

use crate::error::CoreResult;
use crate::model::EmulatorProfile;

/// A profile file that could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenProfile {
    /// File name (`snes.toml`).
    pub file: String,
    pub message: String,
}

/// Valid profiles sorted by id, plus the files that were skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileList {
    pub profiles: Vec<EmulatorProfile>,
    pub broken: Vec<BrokenProfile>,
}

impl ProfileList {
    /// The valid profile `id`.
    pub fn get(&self, id: &str) -> Option<&EmulatorProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }
}

/// Stores emulator profiles.
pub trait EmulatorProfiles: Send + Sync {
    /// Every profile (enabled or not); broken ones are listed apart.
    fn load(&self) -> CoreResult<ProfileList>;
    /// Writes `profile` under its id (creates or replaces); it must be valid.
    fn save(&self, profile: &EmulatorProfile) -> CoreResult<()>;
    /// Removes the profile `id` (no error if it does not exist).
    fn delete(&self, id: &str) -> CoreResult<()>;
}
