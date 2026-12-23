//! `ProtonControl`: what the UIs see and ask of the Proton builds lico manages by itself
//! (`ProtonView` of a game, choice of a build, going back). Implemented in `launchers::builds`.

use std::time::SystemTime;

use crate::error::CoreResult;
use crate::model::{Game, GameId};

/// A build that can run games now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildInfo {
    pub name: String,
    pub released: Option<SystemTime>,
    /// The one lico uses for automatic games.
    pub recommended: bool,
    /// Its author says not to use it any more.
    pub withdrawn: bool,
}

/// A build being fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildDownload {
    pub name: String,
    /// Downloaded part; 100 = being unpacked.
    pub percent: u8,
}

/// Builds as a whole (settings).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtonStatus {
    pub recommended: Option<BuildInfo>,
    pub download: Option<BuildDownload>,
}

/// Builds seen from one game.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtonView {
    /// What "automatic" gives now.
    pub automatic: BuildInfo,
    /// Builds to choose from, newest first.
    pub builds: Vec<BuildInfo>,
    /// The user's choice (`None` = automatic).
    pub pinned: Option<String>,
    /// Build "back to the previous version" returns to, when there is a copy to put back.
    pub previous: Option<String>,
    pub download: Option<BuildDownload>,
}

/// Result of `ProtonControl::go_back`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoneBack {
    Done,
    /// The older build is no longer on this PC: it is being downloaded, ask again afterwards.
    Downloading,
}

/// Builds managed by lico.
pub trait ProtonControl: Send + Sync {
    /// Overall state.
    fn status(&self) -> ProtonStatus;
    /// Choices for `game`; `None` when its Proton is not lico's business (Steam, Linux games,
    /// a precise build chosen in Heroic).
    fn view(&self, game: &Game) -> Option<ProtonView>;
    /// Uses `build` for `game` from the next launch on (`None` = automatic).
    fn choose(&self, game: &GameId, build: Option<&str>) -> CoreResult<()>;
    /// Puts back the copy made before the last change, with the newest saves, and keeps the
    /// game on that build. Can take a while.
    fn go_back(&self, game: &GameId) -> CoreResult<GoneBack>;
    /// The settings changed: looks again at what there is to do.
    fn wake(&self);
    /// Calls `listener` (from any thread) when `status` or a `view` changed.
    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>);
}
