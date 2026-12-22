//! Carries out the `Effect`s of the state machine through the services (launch, quit, power,
//! labels, saves, settings) and shows failures as toasts.

use std::time::Duration;

use lico_core::model::GameId;
use lico_core::model::gamepad;
use lico_core::services::{edit_game, set_label};
use slint::TimerMode;

use super::Shell;
use crate::state::Effect;

/// How long a toast stays on screen.
const TOAST_DURATION: Duration = Duration::from_secs(5);

impl Shell {
    pub(super) fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Launch(id) => self.launch(&id),
                Effect::QuitGame => match self.services.control.quit() {
                    Ok(()) => self.quitting = true,
                    Err(err) => self.toast(3, &err.to_string()),
                },
                Effect::Power(action) => {
                    if let Err(err) = self.services.power.request(action) {
                        self.toast(3, &err.to_string());
                    }
                }
                Effect::Exit => {
                    if self.state.running.is_some()
                        && let Err(err) = self.services.control.quit()
                    {
                        tracing::warn!(%err, "cannot quit the running game");
                    }
                    tracing::info!("leaving console mode");
                    if let Err(err) = slint::quit_event_loop() {
                        tracing::error!(%err, "cannot stop the event loop");
                    }
                }
                Effect::AnotherGameRunning => self.toast(1, ""),
                Effect::SetSwitchMode(on) => match self.services.settings.set_dedicated_session(on)
                {
                    Ok(()) => tracing::info!(dedicated = on, "switch method saved"),
                    Err(err) => {
                        self.state.dedicated_session = !on;
                        self.toast(3, &err);
                    }
                },
                Effect::SaveSort(order) => {
                    if let Err(err) = self.services.filters.set_sort_order(order) {
                        tracing::warn!(%err, "cannot remember the sort order");
                    }
                }
                Effect::OpenVersions(game) => match self.services.saves.versions(&game) {
                    Ok(versions) => self.state.show_versions(versions),
                    Err(err) => self.toast(6, &err.to_string()),
                },
                Effect::Restore { game, version } => self.restore(&game, version),
                Effect::SetPlayWith { game, choice } => {
                    let set = |g: &mut _| gamepad::set_play_with(g, choice);
                    match edit_game(self.services.games.as_ref(), &game, set) {
                        Ok(_) => tracing::info!(%game, ?choice, "play with changed"),
                        Err(err) => self.toast(3, &err.to_string()),
                    }
                    self.reload();
                }
                Effect::SetLabel { game, name, on } => {
                    match set_label(self.services.games.as_ref(), &game, &name, on) {
                        Ok(_) => tracing::info!(%game, name, on, "label changed"),
                        Err(err) => self.toast(3, &err.to_string()),
                    }
                    self.reload();
                }
            }
        }
        self.input
            .set_navigation_paused(self.state.navigation_paused());
    }

    fn launch(&mut self, id: &GameId) {
        let Some(entry) = self.state.library.position(id) else {
            return;
        };
        let game = self.state.library.entries[entry].game.clone();
        tracing::info!(game = %game.id, title = game.title, "launching");
        match self.services.control.launch(&game) {
            Ok(()) => self.state.set_running(Some(game.id)),
            Err(err) => self.toast(2, &err.to_string()),
        }
    }

    /// Puts a save version back, unless the game is running (it would overwrite it).
    fn restore(&mut self, id: &GameId, version: i64) {
        if self.state.running.as_ref() == Some(id) {
            self.toast(7, "");
            return;
        }
        let (Some(entry), Some(version)) = (
            self.state.library.position(id),
            self.state
                .versions
                .iter()
                .find(|v| v.id == version)
                .cloned(),
        ) else {
            return;
        };
        let game = self.state.library.entries[entry].game.clone();
        match self.services.saves.restore(&game, &version) {
            Ok(()) => {
                tracing::info!(game = %game.id, version = version.id, "save version restored");
                self.toast(5, "");
            }
            Err(err) => {
                tracing::warn!(game = %game.id, %err, "restore failed");
                self.toast(6, &err.to_string());
            }
        }
    }

    /// Shows message `kind` (codes of `Texts.toast`) for a few seconds.
    pub(super) fn toast(&mut self, kind: i32, detail: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_toast_kind(kind);
        ui.set_toast_detail(detail.into());
        ui.set_toast_shown(true);
        let weak = self.ui.clone();
        self.toast_timer
            .start(TimerMode::SingleShot, TOAST_DURATION, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast_shown(false);
                }
            });
    }
}
