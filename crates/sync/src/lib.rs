//! NAS features: `RemoteStorage` implementations (`RsyncRemote`: rsync over SSH; `FolderRemote`:
//! a folder on this PC, e.g. a mounted share, also used by tests), `SaveSync` (save versions ↔
//! NAS, conflicts) and `LibrarySync` (store-less games, ROMs, emulators on demand). External
//! commands go through `CommandRunner`. Must not contain UI code nor save-location logic.

mod folder;
mod library;
mod rsync;
mod runner;
mod saves;
mod worker;

pub use folder::FolderRemote;
pub use library::{GameInfo, LibrarySync};
pub use rsync::{PARTIAL_DIR, RsyncRemote, RsyncSettings, sh_quote};
pub use runner::{CommandOutput, CommandRunner, SystemRunner};
pub use saves::SaveSync;
pub use worker::{NasBuild, NasSetup, NasWorker};
