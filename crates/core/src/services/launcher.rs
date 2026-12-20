//! `Launcher`: starts a game of one source (Steam, Heroic, emulator, native).
//! Each impl decides how to build the command and how to watch the game until it ends.

use crate::error::CoreResult;
use crate::model::Game;

use super::{RunningProcess, Sourced};

/// Starts games of the source returned by `Sourced::source`.
pub trait Launcher: Sourced + Send + Sync {
    /// Starts `game` and returns a handle that `wait`s until the game really ends
    /// (for Steam this may watch the game process, not the `steam` client call).
    fn launch(&self, game: &Game) -> CoreResult<Box<dyn RunningProcess>>;
}
