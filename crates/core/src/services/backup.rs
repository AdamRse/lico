//! `GameBackup`: keeps a copy of downloaded games (GOG's installers, archives) on the NAS, on its
//! own thread, next to the installation: what to save (`BackupRequest`), how it goes
//! (`BackupState`), the user's answer when both copies conflict, and what the installation showed
//! of the files (`Verdict`): nothing is removed from the NAS before it. Implemented in `sync`.

use std::path::{Path, PathBuf};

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
    /// Another installer, which shows its own window. Not saved on the NAS.
    Setup,
    /// The game itself, ready to be played where it is. Not saved on the NAS.
    Program,
}

/// A game to save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRequest {
    pub title: String,
    pub kind: DownloadKind,
    /// Its files, all in the same folder.
    pub files: Vec<PathBuf>,
    /// Being installed: `judge` will tell whether the files are good.
    pub on_trial: bool,
}

/// What the installation showed of the files being saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Installed: they may replace an older version.
    Good,
    /// Damaged or incomplete: not worth keeping.
    Bad,
    /// Cancelled, or failed for another reason: kept, next to the older version.
    Unknown,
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
    /// All sent; waits for `judge`.
    Waiting {
        title: String,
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
    /// The files turned out to be bad: those sent were removed.
    Rejected {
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
    /// How the installation of a game `on_trial` ended; `file` = its first file.
    fn judge(&self, file: &Path, verdict: Verdict);
    /// Gives up the backup under way.
    fn cancel(&self);
    fn state(&self) -> BackupState;
    /// Calls `listener` (from any thread) when `state` changed.
    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>);
}
