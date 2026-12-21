//! In-memory emulator profiles.

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::lock;
use crate::error::CoreResult;
use crate::model::EmulatorProfile;
use crate::services::{EmulatorProfiles, ProfileList};

/// Profiles kept in a map by id.
#[derive(Debug, Default)]
pub struct MemoryProfiles {
    pub profiles: Mutex<BTreeMap<String, EmulatorProfile>>,
}

impl MemoryProfiles {
    /// A store holding `profiles`.
    pub fn with(profiles: impl IntoIterator<Item = EmulatorProfile>) -> Self {
        let map = profiles.into_iter().map(|p| (p.id.clone(), p)).collect();
        Self {
            profiles: Mutex::new(map),
        }
    }
}

impl EmulatorProfiles for MemoryProfiles {
    fn load(&self) -> CoreResult<ProfileList> {
        Ok(ProfileList {
            profiles: lock(&self.profiles).values().cloned().collect(),
            broken: Vec::new(),
        })
    }

    fn save(&self, profile: &EmulatorProfile) -> CoreResult<()> {
        lock(&self.profiles).insert(profile.id.clone(), profile.clone());
        Ok(())
    }

    fn delete(&self, id: &str) -> CoreResult<()> {
        lock(&self.profiles).remove(id);
        Ok(())
    }
}
