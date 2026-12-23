//! Start and end of games in the console: launches in a thread (saves are copied first, which can
//! take a while), follows `GameEvent`s, and decides when the game is really there: its window
//! took the focus from lico's. Works the same on every compositor, without asking it anything.

use std::time::Duration;

use lico_core::model::GameId;
use lico_core::services::GameEvent;
use slint::{Timer, TimerMode};

use super::Shell;
use super::events::UiEvent;
use crate::state::LaunchStep;

/// How long lico must stay without the focus: ignores windows that only flash by.
const SETTLE: Duration = Duration::from_secs(1);

/// Timers of a start; both end in `Shell::on_game_shown`.
pub(super) struct LaunchTimers {
    settle: Timer,
    /// A game whose window is never noticed must not leave the loading screen on forever.
    timeout: Timer,
    longest: Duration,
}

impl LaunchTimers {
    pub(super) fn new(longest: Duration) -> Self {
        Self {
            settle: Timer::default(),
            timeout: Timer::default(),
            longest,
        }
    }
}

impl Shell {
    pub(super) fn launch(&mut self, id: &GameId) {
        let Some(entry) = self.state.library.position(id) else {
            return;
        };
        let game = self.state.library.entries[entry].game.clone();
        tracing::info!(game = %game.id, title = game.title, "launching");
        self.state.set_launching(game.id.clone());
        let control = self.services.control.clone();
        let (sender, ui) = (self.sender.clone(), self.ui.clone());
        let spawned = std::thread::Builder::new()
            .name("lico-launch".into())
            .spawn(move || {
                if let Err(err) = control.launch(&game) {
                    let failed = GameEvent::Failed {
                        game: game.id,
                        error: err.to_string(),
                    };
                    // Both fail only when the console is closing.
                    let _ = sender.send(UiEvent::Game(failed));
                    let _ = ui.upgrade_in_event_loop(|ui| ui.invoke_pump());
                }
            });
        if let Err(err) = spawned {
            self.state.set_running(None);
            self.toast(2, &err.to_string());
        }
    }

    pub(super) fn on_game(&mut self, event: GameEvent) {
        match event {
            GameEvent::CopyingPrefix(id) => {
                let effects = self.state.launch_step(&id, LaunchStep::CopyingPrefix);
                self.apply(effects);
            }
            GameEvent::Launching(id) => {
                let effects = self.state.launch_step(&id, LaunchStep::Waiting);
                self.apply(effects);
            }
            GameEvent::Started(id) => {
                let effects = self.state.launch_step(&id, LaunchStep::Starting);
                self.apply(effects);
                self.shown_after(&self.launch_timers.timeout, self.launch_timers.longest);
            }
            GameEvent::Ended { game, played, code } => {
                tracing::info!(%game, ?played, ?code, "game ended");
                let cancelled = self.state.launch == Some(LaunchStep::Cancelling);
                self.game_over();
                if !cancelled && code.is_some_and(|c| c != 0) && played < Duration::from_secs(10) {
                    self.toast(4, &code.unwrap_or_default().to_string());
                }
            }
            GameEvent::Failed { game, error } => {
                tracing::warn!(%game, error, "game failed");
                self.game_over();
                self.toast(2, &error);
            }
        }
        self.watch_focus();
        self.render(false);
    }

    fn game_over(&mut self) {
        self.quitting = false;
        self.launch_timers.timeout.stop();
        self.state.set_running(None);
        self.reload();
    }

    /// lico's window got or lost the focus.
    pub(super) fn on_window_active(&mut self, active: bool) {
        tracing::debug!(active, "console window focus");
        self.state.set_window_active(active);
        self.watch_focus();
        self.render(false);
    }

    /// The game's window is there (or `start_timeout` has passed).
    pub(super) fn on_game_shown(&mut self) {
        if self.state.launch != Some(LaunchStep::Starting) {
            return;
        }
        tracing::info!(focus_lost = !self.state.window_active, "game on screen");
        self.launch_timers.timeout.stop();
        let game = self.state.running.clone();
        self.state.set_running(game);
        self.render(false);
    }

    /// Another window has the focus while the game's process runs: it is the game's, if it lasts.
    fn watch_focus(&self) {
        let settle = &self.launch_timers.settle;
        if self.state.launch != Some(LaunchStep::Starting) || self.state.window_active {
            settle.stop();
        } else if !settle.running() {
            self.shown_after(settle, SETTLE);
        }
    }

    fn shown_after(&self, timer: &Timer, delay: Duration) {
        let ui = self.ui.clone();
        timer.start(TimerMode::SingleShot, delay, move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_game_shown();
            }
        });
    }
}
