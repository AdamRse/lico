//! `GamepadLookup`: asks the online stores whether games play with a gamepad and saves the
//! answer on the games (rules: core `model::gamepad`). Each game is asked once, then again after
//! `retry_after` while it is not fully supported. Blocks; called from background threads only.

use std::sync::Arc;
use std::time::Duration;

use lico_core::model::{Game, GamepadSupport, gamepad};
use lico_core::services::{Clock, GameRepository, GamepadSource, edit_game};
use tracing::{info, warn};

/// Games failing in a row before giving up until the next run (no network, store refusing).
const MAX_FAILURES: usize = 3;

/// Looks up gamepad support for the library.
pub struct GamepadLookup {
    pub sources: Vec<Arc<dyn GamepadSource>>,
    pub games: Arc<dyn GameRepository>,
    pub clock: Arc<dyn Clock>,
    /// Delay before a game is asked again.
    pub retry_after: Duration,
}

impl GamepadLookup {
    /// Asks about every game of `games` that needs it; `changed` gets each game whose support
    /// changed, once saved.
    pub fn run(&self, games: &[Game], changed: impl Fn(&Game)) {
        let mut failures = 0;
        for game in games {
            if !gamepad::needs_support_lookup(game, self.clock.now(), self.retry_after) {
                continue;
            }
            let Some(found) = self.ask(game) else {
                failures += 1;
                if failures == MAX_FAILURES {
                    info!("gamepad support lookup stopped: tried again next time");
                    return;
                }
                continue;
            };
            failures = 0;
            let now = self.clock.now();
            let saved = edit_game(self.games.as_ref(), &game.id, |g| {
                gamepad::set_detected_support(g, found, now);
            });
            match saved {
                Ok(Some(new)) => {
                    info!(game = %game.id, support = ?found, "gamepad support looked up");
                    if gamepad::detected_support(&new) != gamepad::detected_support(game) {
                        changed(&new);
                    }
                }
                Ok(None) => {}
                Err(err) => warn!(game = %game.id, %err, "cannot save gamepad support"),
            }
        }
    }

    /// The best answer of the sources (stores do not all know the partial level). Outer `None`
    /// = a source failed and no other said "full": not a complete answer.
    fn ask(&self, game: &Game) -> Option<Option<GamepadSupport>> {
        let mut best = None;
        let mut failed = false;
        for source in &self.sources {
            match source.support(game) {
                Ok(found) => best = best.max(found),
                Err(err) => {
                    failed = true;
                    warn!(source = source.name(), game = %game.id, %err, "gamepad support unavailable");
                }
            }
            if best == Some(GamepadSupport::Full) {
                return Some(best);
            }
        }
        (!failed).then_some(best)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Mutex;

    use lico_core::model::{PlayWith, SourceId};
    use lico_core::testing::{FixedClock, MemoryRepos};
    use lico_core::{CoreError, CoreResult};

    use super::*;

    /// Answers by external id (missing = error), counting calls.
    struct Fake {
        answers: Vec<(&'static str, Option<GamepadSupport>)>,
        calls: Mutex<usize>,
    }

    impl GamepadSource for Fake {
        fn name(&self) -> &str {
            "fake"
        }
        fn support(&self, game: &Game) -> CoreResult<Option<GamepadSupport>> {
            *self.calls.lock().unwrap() += 1;
            self.answers
                .iter()
                .find(|(id, _)| *id == game.external_id)
                .map(|(_, a)| *a)
                .ok_or_else(|| CoreError::backend("offline", "mock"))
        }
    }

    fn fake(answers: &[(&'static str, Option<GamepadSupport>)]) -> Arc<Fake> {
        Arc::new(Fake {
            answers: answers.to_vec(),
            calls: Mutex::new(0),
        })
    }

    fn setup(
        ids: &[&str],
        sources: Vec<Arc<dyn GamepadSource>>,
    ) -> (Arc<MemoryRepos>, GamepadLookup) {
        let repos = Arc::new(MemoryRepos::default());
        for id in ids {
            repos
                .upsert_game(&Game::new(SourceId::GOG, *id, *id))
                .unwrap();
        }
        let lookup = GamepadLookup {
            sources,
            games: repos.clone(),
            clock: Arc::new(FixedClock::at(1_000_000)),
            retry_after: Duration::from_secs(86_400),
        };
        (repos, lookup)
    }

    #[test]
    fn best_answer_is_saved_once_and_reported() {
        use GamepadSupport::{Discouraged, Full, KeyboardOnly};
        let first = fake(&[("a", Some(KeyboardOnly)), ("b", Some(Full)), ("c", None)]);
        let second = fake(&[("a", Some(Discouraged)), ("c", None)]);
        let (repos, lookup) = setup(&["a", "b", "c"], vec![first, second.clone()]);
        // Edited by the user after the list was read: kept.
        let games = repos.games().unwrap();
        edit_game(repos.as_ref(), &games[0].id, |g| {
            gamepad::set_play_with(g, Some(PlayWith::Gamepad));
        })
        .unwrap();
        let changed = RefCell::new(Vec::new());
        lookup.run(&games, |g| changed.borrow_mut().push(g.external_id.clone()));
        assert_eq!(*changed.borrow(), ["a", "b"]);
        assert_eq!(*second.calls.lock().unwrap(), 2, "not asked after a full");
        let games = repos.games().unwrap();
        assert_eq!(gamepad::detected_support(&games[0]), Some(Discouraged));
        assert_eq!(gamepad::play_with(&games[0]), Some(PlayWith::Gamepad));
        lookup.run(&games, |_| panic!("nothing left to ask"));
        assert_eq!(*second.calls.lock().unwrap(), 2);
    }

    #[test]
    fn failures_are_not_remembered_and_stop_the_run() {
        let down = fake(&[]);
        let (repos, lookup) = setup(&["a", "b", "c", "d", "e"], vec![down.clone()]);
        lookup.run(&repos.games().unwrap(), |_| panic!("no answer"));
        assert_eq!(*down.calls.lock().unwrap(), MAX_FAILURES);
        assert!(
            repos
                .games()
                .unwrap()
                .iter()
                .all(|g| g.attributes.is_empty())
        );
    }
}
