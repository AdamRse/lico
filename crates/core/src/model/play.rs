//! `PlaySession` (one run of a game, for play time stats) and the app `Mode` (console/desktop).
//! Times are `SystemTime` given by the `Clock` service, never read here.

use std::time::{Duration, SystemTime};

use super::GameId;

/// The two lico modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Console,
    Desktop,
}

/// One play session of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaySession {
    pub game: GameId,
    pub started_at: SystemTime,
    /// `None` while the game is running.
    pub ended_at: Option<SystemTime>,
}

impl PlaySession {
    /// Starts a session at `now`.
    pub fn start(game: GameId, now: SystemTime) -> Self {
        Self {
            game,
            started_at: now,
            ended_at: None,
        }
    }

    /// Ends the session at `now`. A second call keeps the first end time.
    pub fn finish(&mut self, now: SystemTime) {
        self.ended_at.get_or_insert(now);
    }

    /// Whether the game is still running.
    pub fn is_running(&self) -> bool {
        self.ended_at.is_none()
    }

    /// Played time; `now` is used while running. Zero if the clock went backwards.
    pub fn duration(&self, now: SystemTime) -> Duration {
        let end = self.ended_at.unwrap_or(now);
        end.duration_since(self.started_at).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceId;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn session() -> PlaySession {
        PlaySession::start(GameId::new(&SourceId::STEAM, "620"), at(100))
    }

    #[test]
    fn running_session_uses_now() {
        let s = session();
        assert!(s.is_running());
        assert_eq!(s.duration(at(160)), Duration::from_secs(60));
    }

    #[test]
    fn finished_session_keeps_first_end() {
        let mut s = session();
        s.finish(at(130));
        s.finish(at(500));
        assert!(!s.is_running());
        assert_eq!(s.duration(at(999)), Duration::from_secs(30));
    }

    #[test]
    fn clock_going_backwards_gives_zero() {
        let mut s = session();
        s.finish(at(50));
        assert_eq!(s.duration(at(50)), Duration::ZERO);
    }
}
