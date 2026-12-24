//! `GameBackup`: keeps a copy of downloaded games (GOG's installers, archives) on the NAS, on its
//! own, whatever becomes of the installation: what to save (`BackupRequest`), how it goes
//! (`BackupState`), and the user's answer when both copies conflict. Implemented in `sync`.

use std::path::PathBuf;

use super::RemoteError;
use crate::model::BackupConflict;

/// What a downloaded game is made of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DownloadKind {
    /// GOG's offline installers.
    #[default]
    Installers,
    /// One zip, 7z or tar file.
    Archive,
}

/// A game to save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRequest {
    pub title: String,
    pub kind: DownloadKind,
    /// Its files, all in the same folder.
    pub files: Vec<PathBuf>,
}

/// How a backup ended well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupResult {
    Sent,
    /// The NAS had it all.
    AlreadyThere,
    /// The NAS has a newer version (this one): kept.
    NasNewer(String),
    /// The user kept the NAS's copy.
    Kept,
}

/// Where the backup is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum BackupState {
    #[default]
    Idle,
    /// Comparing with the NAS.
    Looking {
        title: String,
    },
    Sending {
        title: String,
        /// 0 to 100.
        percent: u8,
        /// Asked to stop: it does after the file being sent.
        stopping: bool,
    },
    /// Waits for `answer`.
    Asking {
        title: String,
        conflict: BackupConflict,
    },
    Done {
        title: String,
        result: BackupResult,
    },
    /// Files already sent stay, and are not sent again next time.
    Cancelled {
        title: String,
    },
    Failed {
        title: String,
        error: RemoteError,
    },
}

/// Saves downloaded games on the NAS, one after the other, in the background.
pub trait GameBackup: Send + Sync {
    /// Queues a backup (returns at once).
    fn start(&self, request: BackupRequest);
    /// Answer to `Asking`: replace the NAS's copy, or keep it.
    fn answer(&self, replace: bool);
    /// Gives up the backup under way.
    fn cancel(&self);
    fn state(&self) -> BackupState;
    /// Calls `listener` (from any thread) when `state` changed.
    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>);
}
