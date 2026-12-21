//! A save version: a compressed copy of a game's save locations taken at one moment
//! (`SaveVersion`), why it was taken (`VersionReason`), and the retention rule (`to_prune`).

use std::path::PathBuf;
use std::time::SystemTime;

use super::GameId;

/// Why a version was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VersionReason {
    /// Before the game starts.
    BeforeGame,
    /// After the game ended.
    AfterGame,
    /// State replaced by a restore (so the restore can be undone).
    BeforeRestore,
    /// Asked by the user.
    Manual,
}

impl VersionReason {
    /// Stored name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BeforeGame => "before-game",
            Self::AfterGame => "after-game",
            Self::BeforeRestore => "before-restore",
            Self::Manual => "manual",
        }
    }

    /// From the stored name (unknown = manual).
    pub fn parse(name: &str) -> Self {
        match name {
            "before-game" => Self::BeforeGame,
            "after-game" => Self::AfterGame,
            "before-restore" => Self::BeforeRestore,
            _ => Self::Manual,
        }
    }
}

/// One stored version of a game's saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveVersion {
    /// Repository id (0 before it is stored).
    pub id: i64,
    pub game: GameId,
    pub created_at: SystemTime,
    pub reason: VersionReason,
    /// Archive file name inside the game's versions folder.
    pub file: String,
    /// Archive size in bytes.
    pub size: u64,
    /// Summary of the saved files (names, sizes, times): equal = nothing changed.
    pub fingerprint: String,
    /// Save locations copied, in archive order (entry `<index>/...`).
    pub locations: Vec<PathBuf>,
}

/// What asking for a new version gave (for the UIs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotKind {
    Created,
    /// Same files as the newest version: nothing made.
    Unchanged,
    /// No save location exists.
    NoSaves,
    /// Saves bigger than the limit (bytes).
    TooBig(u64),
}

/// Versions to delete so that at most `keep` remain, oldest first. `versions` newest first.
pub fn to_prune(versions: &[SaveVersion], keep: usize) -> Vec<&SaveVersion> {
    versions.iter().skip(keep.max(1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn reasons_round_trip_and_prune_keeps_the_newest() {
        for r in [
            VersionReason::BeforeGame,
            VersionReason::AfterGame,
            VersionReason::BeforeRestore,
            VersionReason::Manual,
        ] {
            assert_eq!(VersionReason::parse(r.as_str()), r);
        }
        let v = |id: i64| SaveVersion {
            id,
            game: GameId::parse("native:x").unwrap(),
            created_at: SystemTime::UNIX_EPOCH + Duration::from_secs(id as u64),
            reason: VersionReason::AfterGame,
            file: format!("{id}.tar.gz"),
            size: 1,
            fingerprint: String::new(),
            locations: Vec::new(),
        };
        let all = [v(3), v(2), v(1)];
        let ids: Vec<i64> = to_prune(&all, 2).iter().map(|v| v.id).collect();
        assert_eq!(ids, [1]);
        // At least one version is always kept.
        assert_eq!(to_prune(&all, 0).len(), 2);
    }
}
