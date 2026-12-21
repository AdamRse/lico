//! `GameControl`: starts and stops the game played in console mode (one at a time) and reports
//! what happens to it as `GameEvent`s (sent on a channel given at construction).
//! The real implementation (process supervision, play time) lives in `launchers`.

use std::time::Duration;

use crate::error::CoreResult;
use crate::model::{Game, GameId};

/// What happened to the running game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEvent {
    /// The game process was started.
    Started(GameId),
    /// The game ended (by itself or after "quit game"); `played` was added to its play time.
    Ended {
        game: GameId,
        played: Duration,
        /// Exit code; `None` if killed by a signal or unknown.
        code: Option<i32>,
    },
    /// The game could not be started or watched.
    Failed { game: GameId, error: String },
}

/// Launches games and quits the running one.
pub trait GameControl: Send + Sync {
    /// Starts `game`. Fails if a game already runs or the launcher refuses it.
    fn launch(&self, game: &Game) -> CoreResult<()>;
    /// Asks the running game to close, then forces it after the configured delay.
    /// Does nothing if no game runs.
    fn quit(&self) -> CoreResult<()>;
    /// The game currently running, if any.
    fn running(&self) -> Option<GameId>;
}

/// Work done around a game session (save versions). Implementations log their failures: a hook
/// never stops a game from starting.
pub trait GameHooks: Send + Sync {
    /// Right before the game starts (blocks the launch while it runs).
    fn before_launch(&self, game: &Game);
    /// After the game ended, in the thread that watched it.
    fn after_end(&self, game: &Game);
}
