//! `NasControl`: what the UIs ask of the NAS (`NasJob`) and what they hear back (`NasEvent`).
//! Jobs run one at a time on the NAS thread (implemented in `sync`); events are given to the
//! listener the UI set, from that thread (the UI moves them to its own thread).

use super::{RemoteResult, TransferProgress, TransferReport};
use crate::model::{Direction, GameId, GameSync, InstalledGame, LibraryItem};

/// A request to the NAS thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NasJob {
    /// Connection test with the current settings.
    Check,
    /// Sends one game's save versions (after a game, or asked).
    SyncGame(GameId),
    /// Sends every game waiting (at start, or asked).
    SyncWaiting,
    /// Conflict answer: keep this PC's saves.
    KeepLocal(GameId),
    /// Conflict answer: restore the newest NAS saves.
    TakeRemote(GameId),
    /// Copies one game's NAS versions back here.
    Fetch(GameId),
    /// Copies every game's NAS versions back here.
    FetchAll,
    /// Lists the library items (here and on the NAS).
    Items,
    /// Copies one item; `dry_run` = only tell what would be copied.
    Transfer {
        item: LibraryItem,
        direction: Direction,
        dry_run: bool,
    },
}

/// What happened on the NAS thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NasEvent {
    /// The NAS thread started (`true`) or finished (`false`) a job.
    Busy(bool),
    /// A game's save state changed.
    State(GameSync),
    /// Result of `Check`.
    Checked(RemoteResult<()>),
    /// Result of `Items`.
    Items(RemoteResult<Vec<LibraryItem>>),
    /// Progress of the running copy.
    Progress(TransferProgress),
    /// Result of `Transfer`.
    Transferred {
        item: LibraryItem,
        direction: Direction,
        dry_run: bool,
        result: RemoteResult<TransferReport>,
        /// The game added or updated by the copy of an archive.
        installed: Option<InstalledGame>,
    },
    /// Result of `Fetch`/`FetchAll`/`TakeRemote`: versions added here.
    Fetched(RemoteResult<usize>),
    /// Result of `SyncWaiting`: games sent and games still waiting.
    Synced { sent: usize, waiting: usize },
}

/// Access to the NAS thread.
pub trait NasControl: Send + Sync {
    /// Queues a job (returns at once).
    fn request(&self, job: NasJob);
    /// Sets who hears the events (replaces the previous listener).
    fn listen(&self, listener: Box<dyn Fn(NasEvent) + Send + Sync>);
}
