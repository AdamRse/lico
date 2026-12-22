//! `RemoteStorage` implementations: `RsyncRemote` (rsync over SSH, NAS) and `FolderRemote` (a
//! folder on this PC, e.g. a mounted share; also used by tests). External commands go through
//! `CommandRunner`. Must not contain UI code nor save-location logic.

mod folder;
mod rsync;
mod runner;
mod saves;

pub use folder::FolderRemote;
pub use rsync::{PARTIAL_DIR, RsyncRemote, RsyncSettings, sh_quote};
pub use runner::{CommandOutput, CommandRunner, SystemRunner};
pub use saves::SaveSync;
