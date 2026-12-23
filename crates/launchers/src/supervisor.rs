//! `GameSupervisor` (implements `GameControl`): launches one game at a time through the
//! launcher of its source, records the play session (start, then end), reports `GameEvent`s
//! and quits a game gently (terminate) then by force after `quit_grace`. Optional `GameHooks`
//! run before the launch and after the end (save versions).
//! One waiting thread per running game, blocked on `wait` (no polling).

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use lico_core::model::{Game, GameId, PlaySession};
use lico_core::services::{
    Clock, GameControl, GameEvent, GameHooks, Launcher, PlayHistory, ProcessControl, Registry,
    RunningProcess,
};
use lico_core::{CoreError, CoreResult};

/// The game being played.
struct Running {
    game: GameId,
    control: Arc<dyn ProcessControl>,
    /// Disconnected when the game ended; taken by the first quit (its force-stop timer).
    ended: Option<Receiver<()>>,
}

struct Inner {
    launchers: Registry<dyn Launcher>,
    history: Arc<dyn PlayHistory>,
    clock: Arc<dyn Clock>,
    events: Sender<GameEvent>,
    quit_grace: Duration,
    running: Mutex<Option<Running>>,
    hooks: OnceLock<Arc<dyn GameHooks>>,
}

impl Inner {
    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, event: GameEvent) {
        // The UI may be gone (lico closing): nothing left to tell.
        let _ = self.events.send(event);
    }

    fn record(&self, session: &PlaySession) {
        if let Err(err) = self.history.record_session(session) {
            tracing::warn!(%err, game = %session.game, "cannot record the play session");
        }
    }
}

/// Runs games and follows them until they end.
#[derive(Clone)]
pub struct GameSupervisor {
    inner: Arc<Inner>,
}

impl GameSupervisor {
    /// `quit_grace`: time a game gets to close after "quit game" before it is killed.
    pub fn new(
        launchers: Registry<dyn Launcher>,
        history: Arc<dyn PlayHistory>,
        clock: Arc<dyn Clock>,
        events: Sender<GameEvent>,
        quit_grace: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                launchers,
                history,
                clock,
                events,
                quit_grace,
                running: Mutex::new(None),
                hooks: OnceLock::new(),
            }),
        }
    }

    /// Runs `hooks` around every game session (set once; later calls are ignored).
    pub fn set_hooks(&self, hooks: Arc<dyn GameHooks>) {
        if self.inner.hooks.set(hooks).is_err() {
            tracing::warn!("game hooks already set");
        }
    }
}

impl GameControl for GameSupervisor {
    fn launch(&self, game: &Game) -> CoreResult<()> {
        let mut running = self.inner.running();
        if let Some(r) = running.as_ref() {
            return Err(CoreError::backend(
                "a game is already running",
                format!("`{}` is running", r.game),
            ));
        }
        let launcher = self.inner.launchers.get(&game.source)?;
        if let Some(hooks) = self.inner.hooks.get() {
            hooks.before_launch(game);
        }
        let process = launcher.launch(game).inspect_err(|_| {
            if let Some(hooks) = self.inner.hooks.get() {
                hooks.launch_failed(game);
            }
        })?;
        let session = PlaySession::start(game.id.clone(), self.inner.clock.now());
        self.inner.record(&session);
        let (ended_tx, ended_rx) = mpsc::channel();
        *running = Some(Running {
            game: game.id.clone(),
            control: process.control(),
            ended: Some(ended_rx),
        });
        drop(running);
        tracing::info!(game = %game.id, "game launched");
        self.inner.send(GameEvent::Launching(game.id.clone()));
        let inner = Arc::clone(&self.inner);
        let played = game.clone();
        let spawned = std::thread::Builder::new()
            .name("lico-game".into())
            .spawn(move || {
                watch(&inner, process, session, ended_tx);
                if let Some(hooks) = inner.hooks.get() {
                    hooks.after_end(&played);
                }
            });
        if let Err(err) = spawned {
            self.inner.running().take();
            return Err(CoreError::backend("cannot watch the game", err));
        }
        Ok(())
    }

    fn quit(&self) -> CoreResult<()> {
        let mut running = self.inner.running();
        let Some(r) = running.as_mut() else {
            return Ok(());
        };
        tracing::info!(game = %r.game, "asking the game to close");
        r.control.terminate()?;
        // First quit only: force-stop timer (later quits just repeat the polite request).
        if let Some(ended) = r.ended.take() {
            let control = Arc::clone(&r.control);
            let grace = self.inner.quit_grace;
            let game = r.game.clone();
            std::thread::Builder::new()
                .name("lico-quit".into())
                .spawn(move || {
                    if ended.recv_timeout(grace) == Err(RecvTimeoutError::Timeout) {
                        tracing::warn!(%game, ?grace, "game did not close in time: killing it");
                        if let Err(err) = control.kill() {
                            tracing::error!(%err, "cannot kill the game");
                        }
                    }
                })
                .map_err(|e| CoreError::backend("cannot start the quit timer", e))?;
        }
        Ok(())
    }

    fn running(&self) -> Option<GameId> {
        self.inner.running().as_ref().map(|r| r.game.clone())
    }
}

/// Waits for the game's end, records it and reports it.
fn watch(
    inner: &Inner,
    mut process: Box<dyn RunningProcess>,
    mut session: PlaySession,
    ended: Sender<()>,
) {
    let result = process.wait_started().and_then(|()| {
        inner.send(GameEvent::Started(session.game.clone()));
        process.wait()
    });
    session.finish(inner.clock.now());
    inner.record(&session);
    inner.running().take();
    // Wakes the force-stop timer, if any, so it does not kill anything.
    drop(ended);
    let game = session.game.clone();
    match result {
        Ok(status) => {
            let played = session.duration(inner.clock.now());
            tracing::info!(%game, ?played, code = ?status.code, "game ended");
            inner.send(GameEvent::Ended {
                game,
                played,
                code: status.code,
            });
        }
        Err(err) => {
            tracing::warn!(%game, %err, "lost track of the game");
            inner.send(GameEvent::Failed {
                game,
                error: err.to_string(),
            });
        }
    }
}

#[cfg(test)]
#[path = "supervisor_tests.rs"]
mod tests;
