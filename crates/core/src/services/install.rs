//! `GameInstall`: installs Windows games from the offline installers downloaded on gog.com,
//! without Heroic: what a folder holds (`Package`), what the user wants (`InstallRequest`) and how
//! the installation goes (`InstallState`). Implemented in `launchers::install`.

use std::path::{Path, PathBuf};

use crate::model::DetectedRunner;

/// An add-on (DLC) found next to its game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addon {
    pub title: String,
    pub installer: PathBuf,
}

/// A game found in a folder of downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub title: String,
    pub installer: PathBuf,
    pub addons: Vec<Addon>,
    /// Where lico would install it.
    pub dir: PathBuf,
}

/// An installation asked by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRequest {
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
    },
    /// In the library; `failed`: titles of the add-ons that could not be installed.
    Done {
        title: String,
        failed: Vec<String>,
    },
    Failed(InstallProblem),
    Cancelled,
}

/// Installs GOG games, one at a time.
pub trait GameInstall: Send + Sync {
    /// Games whose installer is in `folder`. Reads a few small parts of files only.
    fn find(&self, folder: &Path) -> Result<Vec<Package>, InstallProblem>;
    /// Starts an installation in the background; ignored while another one runs.
    fn start(&self, request: InstallRequest);
    /// Stops the installation and removes what it wrote (a game being updated is kept).
    fn cancel(&self);
    fn state(&self) -> InstallState;
    /// Calls `listener` (from any thread) when `state` changed.
    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>);
}
