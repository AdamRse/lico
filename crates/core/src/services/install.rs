//! `GameInstall`: installs downloaded games without a store: GOG's offline installers and archives
//! (zip, 7z, tar). What the file chosen by the user leads to (`Found`), what the user wants
//! (`InstallRequest`) and how it goes (`InstallState`). Implemented in `launchers::install`.
//! `ArchiveTools`: what it needs to open archives (implemented in `sync`).

use std::path::{Path, PathBuf};

use super::{DownloadKind, RemoteResult};
use crate::model::{DetectedRunner, InstalledGame};

/// An add-on (DLC) found next to its game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addon {
    pub title: String,
    pub installer: PathBuf,
}

/// A game found among the downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub kind: DownloadKind,
    pub title: String,
    /// As its file name tells, `?` if it does not.
    pub version: String,
    /// The file starting the installation, or the archive.
    pub installer: PathBuf,
    pub addons: Vec<Addon>,
    /// Where lico would install it.
    pub dir: PathBuf,
    /// Every whole file of the game and its add-ons, all in one folder: what a backup holds.
    pub files: Vec<PathBuf>,
}

/// What the chosen file or folder leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Never empty.
    pub packages: Vec<Package>,
    /// The one the chosen file belongs to.
    pub selected: usize,
    /// The chosen file cannot start the installation: the package's `installer` does.
    pub redirected: bool,
}

/// An installation asked by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRequest {
    pub kind: DownloadKind,
    pub title: String,
    pub installer: PathBuf,
    /// Add-ons to install after the game, in order.
    pub addons: Vec<Addon>,
    pub dir: PathBuf,
    /// Wine or Proton build running the installer, then the game. A game already installed in
    /// `dir` keeps its own.
    pub runner: DetectedRunner,
}

/// Why a game cannot be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallProblem {
    /// The folder of downloads cannot be read.
    Unreadable(String),
    /// No GOG installer in the folder.
    NoInstaller,
    /// This program is not one of GOG's installers, and there is none next to it.
    NotInstaller(PathBuf),
    /// Neither a program nor an archive lico can open.
    UnknownFile(String),
    /// The archive cannot be unpacked (damaged, protected by a password...).
    BadArchive(String),
    /// No program of this PC unpacks this archive: this one would.
    NoUnpacker(String),
    /// This file of the download is not there.
    MissingPart(String),
    /// This file is not whole: its download did not end.
    BrokenPart(String),
    /// The chosen folder already holds something else.
    FolderInUse,
    /// The chosen folder cannot be used by a Windows program, or not written.
    BadFolder(String),
    /// Bytes needed on the disk, bytes free.
    NoSpace(u64, u64),
    /// Probably an add-on alone: its game is needed.
    AddonOnly,
    /// Installed, but what starts the game was not found: the files are kept in this folder.
    NoExecutable(PathBuf),
    /// The installer failed.
    Failed(String),
}

/// Where the installation is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InstallState {
    #[default]
    Idle,
    Running {
        /// Game or add-on being installed, `step` of `steps`.
        title: String,
        step: usize,
        steps: usize,
        /// Estimate for the whole installation, 0 to 99.
        percent: u8,
        /// An archive is being unpacked.
        unpacking: bool,
    },
    /// In the library; `failed`: titles of the add-ons that could not be installed.
    Done {
        title: String,
        failed: Vec<String>,
        /// From an archive: the programs that may start the game, and the one chosen.
        programs: Option<InstalledGame>,
    },
    Failed(InstallProblem),
    Cancelled,
}

/// The files of a game just unpacked, to put in the library.
#[derive(Debug)]
pub struct ArchiveGame<'a> {
    /// Folder of the unpacked files: they are moved.
    pub content: &'a Path,
    pub archive: &'a Path,
    pub title: &'a str,
    /// Where the game goes, on the same disk as `content`.
    pub folder: &'a Path,
    /// Runs it if it is a Windows game.
    pub runner: Option<&'a DetectedRunner>,
}

/// Opens archives of games.
pub trait ArchiveTools: Send + Sync {
    /// The title of a game from its archive's name; `None` = not an archive.
    fn title(&self, name: &str) -> Option<String>;
    /// The command unpacking `archive` into the existing folder `dir`, with what this PC has.
    fn command(&self, archive: &Path, dir: &Path) -> RemoteResult<(String, Vec<String>)>;
    /// Checks unpacked files, and gives their folder (the only one of the archive, if so).
    fn content(&self, dir: &Path) -> RemoteResult<PathBuf>;
    /// Moves the files in place and adds the game to the library, or updates it.
    fn add(&self, game: &ArchiveGame) -> RemoteResult<InstalledGame>;
}

/// Installs downloaded games, one at a time.
pub trait GameInstall: Send + Sync {
    /// What to install from `chosen`: any file of a download (an add-on or a `.bin` file leads
    /// to its game), an archive, or a folder. Reads a few small parts of files only.
    fn find(&self, chosen: &Path) -> Result<Found, InstallProblem>;
    /// Starts an installation in the background; ignored while another one runs.
    fn start(&self, request: InstallRequest);
    /// Stops the installation and removes what it wrote (a game being updated is kept).
    fn cancel(&self);
    fn state(&self) -> InstallState;
    /// Calls `listener` (from any thread) when `state` changed.
    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>);
}
