//! Vocabulary of the console state machine: screens, focus zones, menu entries, dialogs, panels,
//! and the `Effect`s the shell carries out. A new action starts here.

use lico_core::model::{GameId, PlayWith, SortOrder, Tag};
use lico_core::services::PowerAction;

/// Screens of the stack (the library is always at the bottom).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Library,
    Game,
    Settings,
}

/// Focus area of the library screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Filters,
    Recents,
    Grid,
}

/// Entries of the global (Guide) menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuItem {
    Library,
    Settings,
    QuitGame,
    CancelLaunch,
    Desktop,
    Suspend,
    Reboot,
    PowerOff,
}

/// Actions that need a confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    QuitGame,
    /// Give up a game that is still starting.
    CancelLaunch,
    Power(PowerAction),
    /// Restore the save version at this index of `State::versions`.
    Restore(usize),
}

/// Where the start of a game is at (loading screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchStep {
    /// Work before the launch (save versions).
    Preparing,
    /// Work before the launch: the game's Windows files are copied (new Proton build).
    CopyingPrefix,
    /// The store was asked; the game's process is not there yet.
    Waiting,
    /// The game's process runs, its window is not there yet.
    Starting,
    /// The user gave up: waiting for the game to stop.
    Cancelling,
}

/// Open confirmation dialog; `confirm_focused` false = cancel button focused (safe default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dialog {
    pub kind: Confirm,
    pub confirm_focused: bool,
}

/// Side panels opened with Y (`NavAction::Filter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// Library: sort order, hidden games and tags to filter by.
    Filters,
    /// Game page: what to play the game with, then its labels to tick or untick.
    GameOptions,
    /// Game page: save versions of the game, to restore one.
    SaveVersions,
}

/// Open side panel; `index` = focused line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panel {
    pub kind: PanelKind,
    pub index: usize,
}

/// A line of a side panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelItem {
    Sort(SortOrder),
    /// Also list the games hidden from console mode.
    ShowHidden,
    Tag(Tag),
    /// What to play the game with (`None` = automatic).
    PlayWith(Option<PlayWith>),
    /// Index in `State::versions`.
    Version(usize),
}

/// Open global menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub items: Vec<MenuItem>,
    pub index: usize,
}

/// What the shell must do after an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Launch(GameId),
    QuitGame,
    Power(PowerAction),
    /// Leave console mode (menu "back to desktop", emergency exit, remote command).
    Exit,
    /// Another game already runs: tell the user.
    AnotherGameRunning,
    /// The user picked a sort order: remember it.
    SaveSort(SortOrder),
    /// List the save versions of this game (then `show_versions`).
    OpenVersions(GameId),
    /// Restore a save version of a game.
    Restore {
        game: GameId,
        version: i64,
    },
    /// The user changed the switch method in console settings (`true` = dedicated session).
    SetSwitchMode(bool),
    /// Remember what the player wants to play a game with, then reload the library.
    SetPlayWith {
        game: GameId,
        choice: Option<PlayWith>,
    },
    /// Add (`on`) or remove a label on a game, then reload the library.
    SetLabel {
        game: GameId,
        name: String,
        on: bool,
    },
}
