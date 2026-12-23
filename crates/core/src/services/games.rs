//! `GameControl`: starts and stops the game played in console mode (one at a time) and reports
//! what happens to it as `GameEvent`s (sent on a channel given at construction).
//! The real implementation (process supervision, play time) lives in `launchers`.

use std::time::Duration;

use crate::error::CoreResult;
use crate::model::{Game, GameId};

/// What happened to the running game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEvent {
    /// The game's Windows files are being copied before a newer Proton build changes them.
    CopyingPrefix(GameId),
    /// The launcher accepted the game; its process may not exist yet (Steam starts it itself).
    Launching(GameId),
    /// The game's process exists (its window may still take a while).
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
    /// The launch failed after `before_launch`: there will be no `after_end`.
    fn launch_failed(&self, _game: &Game) {}
}

/// Several hooks run in order (save versions first, then sending them to the NAS).
pub struct HookChain(pub Vec<std::sync::Arc<dyn GameHooks>>);

impl GameHooks for HookChain {
    fn before_launch(&self, game: &Game) {
        self.0.iter().for_each(|h| h.before_launch(game));
    }

    fn after_end(&self, game: &Game) {
        self.0.iter().for_each(|h| h.after_end(game));
    }

    fn launch_failed(&self, game: &Game) {
        self.0.iter().for_each(|h| h.launch_failed(game));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceId;
    use std::sync::{Arc, Mutex};

    struct Log(&'static str, Arc<Mutex<Vec<String>>>);

    impl GameHooks for Log {
        fn before_launch(&self, _: &Game) {
            self.1.lock().unwrap().push(format!("{} before", self.0));
        }
        fn after_end(&self, _: &Game) {
            self.1.lock().unwrap().push(format!("{} after", self.0));
        }
    }

    #[test]
    fn chain_runs_hooks_in_order() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let chain = HookChain(vec![
            Arc::new(Log("saves", log.clone())),
            Arc::new(Log("nas", log.clone())),
        ]);
        let game = Game::new(SourceId::NATIVE, "g", "G");
        chain.before_launch(&game);
        chain.after_end(&game);
        assert_eq!(
            *log.lock().unwrap(),
            ["saves before", "nas before", "saves after", "nas after"]
        );
    }
}
