//! Service traits implemented by adapter crates (one impl per source/backend, repositories for
//! persistence), plus the
//! `Registry` that plugs implementations by source id. Traits are object-safe, `Send + Sync`,
//! blocking (callers use threads + channels).

mod backup;
mod clock;
mod gamepad;
mod games;
mod install;
mod labels;
mod launcher;
mod library;
mod metadata;
mod nas;
mod power;
mod process;
mod profiles;
mod proton;
mod registry;
mod remote;
mod repository;
mod saves;
mod scanner;
mod session;
mod setup;
mod sound;

pub use backup::{BackupRequest, BackupResult, BackupState, DownloadKind, GameBackup, Verdict};
pub use clock::{Clock, SystemClock};
pub use gamepad::{GamepadSource, edit_game};
pub use games::{GameControl, GameEvent, GameHooks, HookChain};
pub use install::{
    Addon, ArchiveGame, ArchiveTools, Found, GameInstall, InstallProblem, InstallRequest,
    InstallState, InstallWork, Package, Replaced,
};
pub use labels::{delete_label, rename_label, set_label};
pub use launcher::Launcher;
pub use library::{SyncReport, refresh_library, sync_source};
pub use metadata::{MetadataSource, fetch_metadata, fetch_metadata_report};
pub use nas::{NasControl, NasEvent, NasJob};
pub use power::{PowerAction, PowerControl};
pub use process::{ExitStatus, ProcessControl, ProcessRunner, RunningProcess};
pub use profiles::{BrokenProfile, EmulatorProfiles, ProfileList};
pub use proton::{BuildDownload, BuildInfo, GoneBack, ProtonControl, ProtonStatus, ProtonView};
pub use registry::{Registry, Sourced};
pub use remote::{
    RemoteEntry, RemoteError, RemoteProblem, RemoteResult, RemoteStorage, TransferOptions,
    TransferProgress, TransferReport,
};
pub use repository::{
    ArtworkRepository, FilterRepository, GameRepository, PlayHistory, SaveRepository, SaveVersions,
    SyncRepository,
};
pub use saves::{PlacesProvider, SaveLocator, SaveManager, locate_saves};
pub use scanner::LibraryScanner;
pub use session::{SessionBackend, WindowStacking};
pub use setup::SetupControl;
pub use sound::{Cue, SoundPlayer};
