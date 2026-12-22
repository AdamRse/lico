//! NAS state of a game's saves (`GameSync`: synced, pending, failed, conflict) and the conflict
//! rule: the NAS holds save versions this PC does not know and that are newer than its own (or
//! this PC never sent any) → the user must choose. Versions are compared by archive name, which
//! starts with the creation time in milliseconds (`<ms>-<reason>.tar.gz`).

use std::time::SystemTime;

use super::GameId;

/// Where a game's saves stand with the NAS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SyncState {
    /// Every local version is on the NAS.
    Synced,
    /// Versions wait to be sent (NAS off or not tried yet).
    #[default]
    Pending,
    /// The last attempt failed for another reason (see `detail`).
    Failed,
    /// The NAS has newer versions made elsewhere: the user chooses.
    Conflict,
}

impl SyncState {
    /// Stored name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Synced => "synced",
            Self::Pending => "pending",
            Self::Failed => "failed",
            Self::Conflict => "conflict",
        }
    }

    /// From the stored name (unknown = pending, so it is tried again).
    pub fn parse(name: &str) -> Self {
        match name {
            "synced" => Self::Synced,
            "failed" => Self::Failed,
            "conflict" => Self::Conflict,
            _ => Self::Pending,
        }
    }
}

/// NAS record of one game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameSync {
    pub game: GameId,
    pub state: SyncState,
    /// Last time every version was on the NAS (`None` = never).
    pub synced_at: Option<SystemTime>,
    /// Newest NAS archive the user chose to ignore ("keep this PC's saves").
    pub acknowledged: String,
    /// Error detail, or the newest foreign archive for a conflict.
    pub detail: String,
}

impl GameSync {
    /// A game whose versions wait to be sent.
    pub fn pending(game: GameId) -> Self {
        Self {
            game,
            state: SyncState::Pending,
            synced_at: None,
            acknowledged: String::new(),
            detail: String::new(),
        }
    }
}

/// Creation time (ms) at the start of an archive name; `None` if the name has none.
pub fn archive_time(name: &str) -> Option<u64> {
    name.split('-').next()?.parse().ok()
}

/// NAS archives the user must be asked about, newest first: unknown here (`local` names), newer
/// than `acknowledged`, and newer than the newest local version — or any, if this PC never sent
/// its versions (`synced_before` false: e.g. a reinstalled PC).
pub fn foreign_versions<'a>(
    remote: &'a [String],
    local: &[String],
    acknowledged: &str,
    synced_before: bool,
) -> Vec<&'a str> {
    let newest_local = local.iter().filter_map(|n| archive_time(n)).max();
    let ack = archive_time(acknowledged);
    let mut found: Vec<&str> = remote
        .iter()
        .map(String::as_str)
        .filter(|name| !local.iter().any(|l| l == name))
        .filter(|name| {
            let Some(time) = archive_time(name) else {
                return false;
            };
            let after_ack = ack.is_none_or(|a| time > a);
            let after_local = newest_local.is_none_or(|n| time > n);
            after_ack && (after_local || !synced_before)
        })
        .collect();
    found.sort_by_key(|n| std::cmp::Reverse(archive_time(n)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn states_round_trip() {
        for s in [
            SyncState::Synced,
            SyncState::Pending,
            SyncState::Failed,
            SyncState::Conflict,
        ] {
            assert_eq!(SyncState::parse(s.as_str()), s);
        }
        assert_eq!(SyncState::parse("?"), SyncState::Pending);
        assert_eq!(archive_time("1700-after-game.tar.gz"), Some(1700));
        assert_eq!(archive_time("notes.txt"), None);
    }

    #[test]
    fn newer_unknown_versions_are_a_conflict() {
        let local = names(&["300-after-game.tar.gz", "200-before-game.tar.gz"]);
        // Same versions, older ones pruned here but kept on the NAS: no conflict.
        let remote = names(&[
            "100-after-game.tar.gz",
            "200-before-game.tar.gz",
            "300-after-game.tar.gz",
        ]);
        assert!(foreign_versions(&remote, &local, "", true).is_empty());
        // Another PC (or a clock) made a newer one.
        let remote = names(&["300-after-game.tar.gz", "400-after-game.tar.gz", "x.info"]);
        assert_eq!(
            foreign_versions(&remote, &local, "", true),
            ["400-after-game.tar.gz"]
        );
        // The user chose to keep this PC's saves over it.
        assert!(foreign_versions(&remote, &local, "400-after-game.tar.gz", true).is_empty());
    }

    #[test]
    fn a_pc_that_never_sent_asks_about_older_nas_versions() {
        let local = names(&["900-before-game.tar.gz"]);
        let remote = names(&["100-after-game.tar.gz", "500-after-game.tar.gz"]);
        assert_eq!(
            foreign_versions(&remote, &local, "", false),
            ["500-after-game.tar.gz", "100-after-game.tar.gz"]
        );
        assert!(foreign_versions(&remote, &local, "", true).is_empty());
        assert!(foreign_versions(&[], &local, "", false).is_empty());
    }
}
