//! Mocks of the console controls: game control (launch/quit) and power actions.

use std::sync::Mutex;

use super::lock;
use crate::error::{CoreError, CoreResult};
use crate::model::{Game, GameId};
use crate::services::{GameControl, PowerAction, PowerControl};

/// Game control recording calls; a launched game "runs" until `quit` or `finish`.
#[derive(Debug, Default)]
pub struct FakeGameControl {
    /// When true, `launch` fails.
    pub fail: bool,
    launched: Mutex<Vec<GameId>>,
    running: Mutex<Option<GameId>>,
    quits: Mutex<u32>,
}

impl FakeGameControl {
    /// Games launched so far, in order.
    pub fn launched(&self) -> Vec<GameId> {
        lock(&self.launched).clone()
    }

    /// Number of `quit` calls.
    pub fn quits(&self) -> u32 {
        *lock(&self.quits)
    }

    /// Simulates the running game ending by itself.
    pub fn finish(&self) {
        lock(&self.running).take();
    }
}

impl GameControl for FakeGameControl {
    fn launch(&self, game: &Game) -> CoreResult<()> {
        if self.fail {
            return Err(CoreError::backend("launch failed", "mock failure"));
        }
        let mut running = lock(&self.running);
        if running.is_some() {
            return Err(CoreError::backend("a game is already running", "mock"));
        }
        *running = Some(game.id.clone());
        lock(&self.launched).push(game.id.clone());
        Ok(())
    }

    fn quit(&self) -> CoreResult<()> {
        *lock(&self.quits) += 1;
        lock(&self.running).take();
        Ok(())
    }

    fn running(&self) -> Option<GameId> {
        lock(&self.running).clone()
    }
}

/// Power control recording requested actions.
#[derive(Debug, Default)]
pub struct FakePower {
    requests: Mutex<Vec<PowerAction>>,
}

impl FakePower {
    /// Actions requested so far, in order.
    pub fn requests(&self) -> Vec<PowerAction> {
        lock(&self.requests).clone()
    }
}

impl PowerControl for FakePower {
    fn request(&self, action: PowerAction) -> CoreResult<()> {
        lock(&self.requests).push(action);
        Ok(())
    }
}
