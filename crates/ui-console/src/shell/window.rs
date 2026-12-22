//! Moves the console window over or under the running game: applies the `WindowOp`s decided by
//! `overlay` through the compositor (`WindowStacking`) or by hiding and showing the window.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use lico_core::services::WindowStacking;
use slint::{ComponentHandle, TimerMode};

use super::Shell;
use super::overlay::{Placement, WindowOp};

/// Second raise over a game: Steam puts its own window on top when it sees the Guide button
/// (its "Guide button focuses Steam" setting), shortly after lico raised itself.
const RERAISE_DELAY: Duration = Duration::from_millis(700);

impl Shell {
    /// Raises the window once more after `RERAISE_DELAY` if the menu is still open over the game.
    fn reraise_later(&self, stacking: Arc<dyn WindowStacking>) {
        let placement = Rc::clone(&self.placement);
        self.raise_timer
            .start(TimerMode::SingleShot, RERAISE_DELAY, move || {
                if placement.get() == Placement::Raised
                    && let Err(err) = stacking.raise()
                {
                    tracing::warn!(%err, "cannot raise the window again");
                }
            });
    }

    /// Brings the window over the running game when the menu or a dialog opens, hides it when
    /// they close, shows it again when the game ends.
    pub(super) fn place_window(&self) {
        let overlay = self.state.menu.is_some() || self.state.dialog.is_some() || self.quitting;
        let (placement, op) = self
            .placement
            .get()
            // Still starting: lico is the one on top.
            .update(
                self.state.running.is_some() && self.state.launch.is_none(),
                overlay,
            );
        self.placement.set(placement);
        let (Some(op), Some(ui)) = (op, self.ui.upgrade()) else {
            return;
        };
        tracing::debug!(?op, "console window placement");
        if let Some(stacking) = &self.services.stacking {
            let asked = match op {
                WindowOp::Raise | WindowOp::Show => stacking.raise(),
                WindowOp::Hide => stacking.lower(),
            };
            match asked {
                Ok(()) => {
                    if op == WindowOp::Raise {
                        self.reraise_later(Arc::clone(stacking));
                    }
                    return;
                }
                Err(err) => tracing::warn!(%err, via = stacking.name(), "cannot move the window"),
            }
        }
        // Mapping the window again puts it on top (gamescope focuses the newest window).
        let show = || {
            ui.show()
                .map(|()| ui.window().set_fullscreen(self.fullscreen))
        };
        let result = match op {
            WindowOp::Raise => ui.hide().and_then(|()| show()),
            WindowOp::Hide => ui.hide(),
            WindowOp::Show => show(),
        };
        if let Err(err) = result {
            tracing::warn!(%err, ?op, "cannot move the console window");
        }
    }
}
