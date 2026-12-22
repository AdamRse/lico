//! Running game part of the console state machine: the steps of a start (`LaunchStep`), its
//! cancellation (Back, always confirmed), the game really there, its end. The shell reports
//! game events and window focus; must not decide how a game's window is detected.

use input::NavAction;
use lico_core::model::GameId;

use super::{Confirm, Dialog, Effect, LaunchStep, State};

impl State {
    /// "Play" was pressed on `game`.
    pub fn set_launching(&mut self, game: GameId) {
        self.running = Some(game);
        self.launch = Some(LaunchStep::Preparing);
        self.refresh_menu();
    }

    /// The start of `game` moved on. A start cancelled while preparing is stopped here, as soon
    /// as there is something to stop.
    pub fn launch_step(&mut self, game: &GameId, step: LaunchStep) -> Vec<Effect> {
        if self.running.as_ref() != Some(game) {
            return Vec::new();
        }
        match self.launch {
            Some(LaunchStep::Cancelling) if step == LaunchStep::Waiting => vec![Effect::QuitGame],
            Some(LaunchStep::Cancelling) | None => Vec::new(),
            Some(_) => {
                self.launch = Some(step);
                Vec::new()
            }
        }
    }

    /// The running game changed: its window is there (`Some`), or it ended (`None`). Closes a
    /// now pointless dialog about it.
    pub fn set_running(&mut self, game: Option<GameId>) {
        self.running = game;
        self.launch = None;
        self.close_dialog(Confirm::CancelLaunch);
        if self.running.is_none() {
            self.close_dialog(Confirm::QuitGame);
        }
        self.refresh_menu();
    }

    /// lico's window got or lost the focus. Lost during a start: the gamepad may already drive
    /// the game, so it must not answer the cancel dialog too.
    pub fn set_window_active(&mut self, active: bool) {
        self.window_active = active;
        if !active {
            self.close_dialog(Confirm::CancelLaunch);
        }
    }

    /// Whether gamepad navigation should be paused (a game runs and lico shows no overlay).
    pub fn navigation_paused(&self) -> bool {
        let game_has_pad = self.running.is_some() && (self.launch.is_none() || !self.window_active);
        game_has_pad && self.menu.is_none() && self.dialog.is_none()
    }

    /// Loading screen: only Back does something.
    pub(super) fn handle_launching(&mut self, action: NavAction) -> Vec<Effect> {
        if action == NavAction::Back && self.launch != Some(LaunchStep::Cancelling) {
            self.dialog = Some(Dialog {
                kind: Confirm::CancelLaunch,
                confirm_focused: false,
            });
        }
        Vec::new()
    }

    /// The cancellation was confirmed. While preparing, nothing runs yet: see `launch_step`.
    pub(super) fn cancel_launch(&mut self) -> Vec<Effect> {
        match self.launch.replace(LaunchStep::Cancelling) {
            Some(LaunchStep::Waiting | LaunchStep::Starting) => vec![Effect::QuitGame],
            _ => Vec::new(),
        }
    }

    fn close_dialog(&mut self, kind: Confirm) {
        if self.dialog.is_some_and(|d| d.kind == kind) {
            self.dialog = None;
        }
    }

    /// Rebuilds an open menu for the new situation, on the same entry when it is still there.
    fn refresh_menu(&mut self) {
        let Some(old) = self.menu.take() else { return };
        self.open_menu();
        if let Some(menu) = &mut self.menu {
            let same = menu.items.iter().position(|i| *i == old.items[old.index]);
            menu.index = same.unwrap_or(0);
        }
    }
}
