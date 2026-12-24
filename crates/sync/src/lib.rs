//! NAS features: `RemoteStorage` implementations (`SftpRemote`; `RsyncRemote`: rsync over SSH;
//! `FolderRemote`: a folder on this PC, e.g. a mounted share, also used by tests), `SaveSync` (save versions ↔
//! NAS, conflicts) and `LibrarySync` (store-less games, ROMs, emulators on demand) and
//! `BackupWorker` (downloaded games, while they are installed). External
//! commands go through `CommandRunner`. Must not contain UI code nor save-location logic.

mod backup;
mod explain;
mod folder;
mod library;
mod local;
mod rsync;
mod runner;
mod saves;
mod sftp;
mod ssh;
mod worker;

pub use backup::{BackupBuild, BackupTarget, BackupWorker};
pub use folder::FolderRemote;
pub use library::{
    ArchiveInstaller, GameInfo, IsInstalled, LibrarySync, Transferred, WindowsRunner, app_program,
};
pub use local::{PARTIAL_DIR, stamps};
pub use rsync::RsyncRemote;
pub use runner::{CommandOutput, CommandRunner, SystemRunner};
pub use saves::SaveSync;
pub use sftp::SftpRemote;
pub use ssh::SshSettings;
pub use worker::{NasBuild, NasSetup, NasWorker};
