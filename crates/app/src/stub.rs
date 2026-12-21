//! Temporary `GameControl` until real launchers exist (step 11): pretends to start the game
//! (`Started`) and ends it on "quit game" (`Ended`), without running anything.

use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::Duration;

use lico_core::CoreResult;
use lico_core::model::{Game, GameId};
use lico_core::services::{GameControl, GameEvent};

/// Logs launches and reports fake start/end events.
pub struct StubGameControl {
    events: Sender<GameEvent>,
    running: Mutex<Option<GameId>>,
}

impl StubGameControl {
    pub fn new(events: Sender<GameEvent>) -> Self {
        Self {
            events,
            running: Mutex::new(None),
        }
    }

    fn running_slot(&self) -> std::sync::MutexGuard<'_, Option<GameId>> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl GameControl for StubGameControl {
    fn launch(&self, game: &Game) -> CoreResult<()> {
        tracing::info!(game = %game.id, "stub launch (no real launcher yet)");
        *self.running_slot() = Some(game.id.clone());
        let _ = self.events.send(GameEvent::Started(game.id.clone()));
        Ok(())
    }

    fn quit(&self) -> CoreResult<()> {
        if let Some(game) = self.running_slot().take() {
            let _ = self.events.send(GameEvent::Ended {
                game,
                played: Duration::ZERO,
                code: Some(0),
            });
        }
        Ok(())
    }

    fn running(&self) -> Option<GameId> {
        self.running_slot().clone()
    }
}
