//! Where the console window stands while a game runs: a running game covers lico, so opening the
//! menu (Guide) must bring lico back on top, and closing it must give the screen back to the game.
//! A compositor lets a client raise itself only by mapping its window again (gamescope focuses
//! the newest window, KWin activates a newly shown one), so lico hides and shows its window.
//! Pure rule (`Placement::update`), no Slint: the shell applies the returned `WindowOp`.

/// Window state relative to the running game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// Shown normally (no game, or a game just started and lies on top of lico).
    #[default]
    Normal,
    /// Mapped again over the game to show the menu or a dialog.
    Raised,
    /// Hidden so that the game has the screen and the focus.
    Hidden,
}

/// What the shell must do to the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowOp {
    /// Hide then show again: the compositor puts the window on top.
    Raise,
    Hide,
    Show,
}

impl Placement {
    /// New placement after a change; `running` = a game runs, `overlay` = menu or dialog open.
    pub fn update(self, running: bool, overlay: bool) -> (Self, Option<WindowOp>) {
        match (self, running, overlay) {
            // A game is on top of lico: the menu must come above it.
            (Self::Normal | Self::Hidden, true, true) => (Self::Raised, Some(WindowOp::Raise)),
            // Menu closed over a game: give the screen back.
            (Self::Raised, true, false) => (Self::Hidden, Some(WindowOp::Hide)),
            // Game over: lico is the only thing left to show.
            (Self::Hidden, false, _) => (Self::Normal, Some(WindowOp::Show)),
            (Self::Raised, false, _) => (Self::Normal, None),
            (state, _, _) => (state, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_over_a_game_raises_then_hides() {
        let p = Placement::Normal;
        // Game started: lico stays as is (the game window covers it).
        let (p, op) = p.update(true, false);
        assert_eq!((p, op), (Placement::Normal, None));
        let (p, op) = p.update(true, true);
        assert_eq!((p, op), (Placement::Raised, Some(WindowOp::Raise)));
        // Moving inside the menu changes nothing.
        assert_eq!(p.update(true, true), (Placement::Raised, None));
        let (p, op) = p.update(true, false);
        assert_eq!((p, op), (Placement::Hidden, Some(WindowOp::Hide)));
        // Guide again while hidden.
        let (p, op) = p.update(true, true);
        assert_eq!((p, op), (Placement::Raised, Some(WindowOp::Raise)));
    }

    #[test]
    fn game_end_shows_lico_again() {
        assert_eq!(
            Placement::Hidden.update(false, false),
            (Placement::Normal, Some(WindowOp::Show))
        );
        // Quit from the menu: the window is already on top.
        assert_eq!(
            Placement::Raised.update(false, false),
            (Placement::Normal, None)
        );
        assert_eq!(
            Placement::Normal.update(false, true),
            (Placement::Normal, None)
        );
    }
}
