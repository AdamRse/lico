//! `PlaySession` (one run of a game), `PlayStats` (play time totals) and the app `Mode` (console/desktop).
//! Times are `SystemTime` given by the `Clock` service, never read here.

use std::time::{Duration, SystemTime};

use super::GameId;

/// The two lico modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Console,
    Desktop,
}

/// Play totals of one game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayStats {
    pub sessions: u32,
    /// Sum of finished sessions.
    pub total: Duration,
    /// Start of the most recent session.
    pub last_played: Option<SystemTime>,
}

impl PlayStats {
    /// Computes the totals of `sessions` (running ones add no time).
    pub fn from_sessions<'a>(sessions: impl IntoIterator<Item = &'a PlaySession>) -> Self {
        let mut stats = Self::default();
        for s in sessions {
            stats.sessions += 1;
            if let Some(end) = s.ended_at {
                stats.total += end.duration_since(s.started_at).unwrap_or_default();
            }
            stats.last_played = stats.last_played.max(Some(s.started_at));
        }
        stats
    }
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
    fn stats_sum_finished_sessions_only() {
        let mut a = session();
        a.finish(at(160));
        let running = PlaySession::start(a.game.clone(), at(300));
        let stats = PlayStats::from_sessions([&a, &running]);
        assert_eq!(stats.sessions, 2);
        assert_eq!(stats.total, Duration::from_secs(60));
        assert_eq!(stats.last_played, Some(at(300)));
        assert_eq!(PlayStats::from_sessions([]), PlayStats::default());
    }

    #[test]
    fn clock_going_backwards_gives_zero() {
        let mut s = session();
        s.finish(at(50));
        assert_eq!(s.duration(at(50)), Duration::ZERO);
    }
}
