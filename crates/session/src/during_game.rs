//! What lico arranges around a running game: `DuringGame` is one kind of help (`fullscreen`,
//! `cursor`, `steam_windows`), `GameHelp` runs them all (implements `GameHooks`). Must not know
//! what each one does.

use lico_core::model::Game;
use lico_core::services::GameHooks;

/// Something set up before a game starts, undone once it is over. Failures are logged:
/// they never stop a game.
pub trait DuringGame: Send + Sync {
    fn start(&self, game: &Game);
    /// Undoes `start`; nothing happens if it was not called.
    fn stop(&self);
}

/// Every help in use.
pub struct GameHelp(pub Vec<Box<dyn DuringGame>>);

impl GameHelp {
    /// Undoes everything (console mode left during a game).
    pub fn stop(&self) {
        self.0.iter().for_each(|h| h.stop());
    }
}

impl GameHooks for GameHelp {
    fn before_launch(&self, game: &Game) {
        self.0.iter().for_each(|h| h.start(game));
    }

    fn after_end(&self, _: &Game) {
        self.stop();
    }

    fn launch_failed(&self, _: &Game) {
        self.stop();
    }
}
