//! `Stop`: tells the Proton builds thread to put its work down at once, because a game starts
//! (unless the user allows work during games) or lico closes. Checked between two blocks of
//! data; must not wait for the thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How often other programs' games are looked for while working (~1 ms each time).
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Reasons to stop.
#[derive(Default)]
pub struct Stop {
    /// A game started by lico runs.
    game: AtomicBool,
    /// Games do not stop the work.
    during_games: AtomicBool,
    closing: AtomicBool,
    /// Tells whether a game started without lico runs.
    other_games: Option<fn() -> bool>,
    looked: Mutex<Option<(Instant, bool)>>,
}

impl Stop {
    pub fn new(other_games: fn() -> bool) -> Self {
        Self {
            other_games: Some(other_games),
            ..Self::default()
        }
    }

    pub fn set_game(&self, running: bool) {
        self.game.store(running, Ordering::SeqCst);
    }

    /// Whether work goes on while a game runs.
    pub fn allow_during_games(&self, allowed: bool) {
        self.during_games.store(allowed, Ordering::SeqCst);
    }

    pub fn close(&self) {
        self.closing.store(true, Ordering::SeqCst);
    }

    pub fn closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }

    /// Whether to stop now.
    pub fn asked(&self) -> bool {
        self.closing() || (!self.during_games.load(Ordering::SeqCst) && self.game_runs())
    }

    /// Whether a game runs, allowed or not: nothing it may use is removed meanwhile.
    pub fn game_runs(&self) -> bool {
        self.game.load(Ordering::SeqCst) || self.other_game()
    }

    fn other_game(&self) -> bool {
        let Some(look) = self.other_games else {
            return false;
        };
        let mut looked = self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        match *looked {
            Some((at, found)) if at.elapsed() < LOOK_EVERY => found,
            _ => {
                let found = look();
                *looked = Some((Instant::now(), found));
                found
            }
        }
    }
}

/// Why work did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Asked by `Stop`: goes on later.
    Stopped,
    Failed(String),
}

impl Failure {
    /// A failure with what was being done.
    pub fn new(what: &str, err: impl std::fmt::Display) -> Self {
        Self::Failed(format!("{what}: {err}"))
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("put down for now"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_for_games_and_closing() {
        let stop = Stop::default();
        assert!(!stop.asked());
        stop.set_game(true);
        assert!(stop.asked());
        stop.allow_during_games(true);
        assert!(!stop.asked() && stop.game_runs());
        stop.allow_during_games(false);
        assert!(stop.asked());
        stop.set_game(false);
        assert!(!stop.asked());
        stop.close();
        assert!(stop.asked() && stop.closing());
        assert!(Stop::new(|| true).asked());
        assert!(!Stop::new(|| false).asked());
    }
}
