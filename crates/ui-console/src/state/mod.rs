//! Console navigation state machine. `State::handle` turns a `NavAction` into focus changes and
//! `Effect`s for the shell. This file: the state, the dispatch, the game page and settings
//! screens; `launch` = game being started, `library` = library screen, `menu` = Guide menu and dialog, `panel` = side panels,
//! `types` = vocabulary. Pure logic (no Slint, no I/O) so every path is unit-tested.

mod launch;
mod library;
mod menu;
mod panel;
mod types;

use std::collections::BTreeMap;

use input::NavAction;
use lico_core::model::{GameId, SaveVersion, SyncState};

use crate::library::Library;
pub use types::{
    Confirm, Dialog, Effect, LaunchStep, Menu, MenuItem, Panel, PanelItem, PanelKind, Screen, Zone,
};

/// Cards per grid line (user choice, step 09).
pub const GRID_COLUMNS: usize = 6;

/// Whole console UI state.
#[derive(Debug, Clone)]
pub struct State {
    pub library: Library,
    stack: Vec<Screen>,
    pub zone: Zone,
    /// Index inside the focused zone.
    pub index: usize,
    /// Game shown on the game page (index in `library.entries`).
    pub page: Option<usize>,
    pub panel: Option<Panel>,
    pub menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    /// The intro animation covers everything; any button skips it.
    pub intro: bool,
    /// Game started from lico, from the moment it is asked until it ended.
    pub running: Option<GameId>,
    /// Where the start of `running` is at; `None` once its window is there.
    pub launch: Option<LaunchStep>,
    /// lico's window has the focus (a game's window takes it).
    pub window_active: bool,
    /// Settings screen: console mode uses the dedicated session (else on top of the desktop).
    pub dedicated_session: bool,
    /// Save versions of the game page's game, newest first (versions panel).
    pub versions: Vec<SaveVersion>,
    /// NAS state of each game's saves; `None` when no NAS is used.
    pub nas: Option<BTreeMap<GameId, SyncState>>,
}

impl State {
    /// Starts on the library, focus on the first recent game, else the first game.
    pub fn new(library: Library) -> Self {
        let mut state = Self {
            library,
            stack: vec![Screen::Library],
            zone: Zone::Grid,
            index: 0,
            page: None,
            panel: None,
            menu: None,
            dialog: None,
            intro: false,
            running: None,
            launch: None,
            window_active: true,
            dedicated_session: true,
            versions: Vec::new(),
            nas: None,
        };
        state.zone = state.default_zone();
        state
    }

    /// Screen on top of the stack.
    pub fn screen(&self) -> Screen {
        self.stack.last().copied().unwrap_or(Screen::Library)
    }

    /// Replaces the library (after a game ended, a rescan...) keeping focus and page when possible.
    pub fn reload(&mut self, library: Library) {
        let page_id = self.page_game().cloned();
        self.library = library;
        self.page = page_id.and_then(|id| self.library.position(&id));
        if self.page.is_none() && self.screen() == Screen::Game {
            self.stack.pop();
            self.panel = None;
        }
        self.clamp_focus();
        self.clamp_panel();
    }

    /// Id of the game shown on the game page.
    pub fn page_game(&self) -> Option<&GameId> {
        self.page
            .and_then(|i| self.library.entries.get(i))
            .map(|e| &e.game.id)
    }

    /// Handles one navigation action.
    pub fn handle(&mut self, action: NavAction) -> Vec<Effect> {
        if action == NavAction::EmergencyExit {
            return vec![Effect::Exit];
        }
        if self.intro {
            self.intro = false;
            return Vec::new();
        }
        if self.dialog.is_some() {
            return self.handle_dialog(action);
        }
        if self.menu.is_some() {
            return self.handle_menu(action);
        }
        if matches!(action, NavAction::Guide | NavAction::Menu) {
            self.open_menu();
            return Vec::new();
        }
        if self.launch.is_some() {
            return self.handle_launching(action);
        }
        if self.panel.is_some() {
            return self.handle_panel(action);
        }
        match self.screen() {
            Screen::Library => self.handle_library(action),
            Screen::Game => self.handle_page(action),
            Screen::Settings => self.handle_settings(action),
        }
    }

    /// Settings screen: one line (switch method), changed with Left/Right/Confirm.
    fn handle_settings(&mut self, action: NavAction) -> Vec<Effect> {
        match action {
            NavAction::Back => {
                self.stack.pop();
                Vec::new()
            }
            NavAction::Left | NavAction::Right | NavAction::Confirm => {
                self.dedicated_session = !self.dedicated_session;
                vec![Effect::SetSwitchMode(self.dedicated_session)]
            }
            _ => Vec::new(),
        }
    }

    /// Mouse click on the settings line.
    pub fn click_setting(&mut self) -> Vec<Effect> {
        if self.screen() != Screen::Settings || self.menu.is_some() || self.dialog.is_some() {
            return Vec::new();
        }
        self.handle(NavAction::Confirm)
    }

    /// Opens the save versions panel with `versions` (newest first) for the game page.
    pub fn show_versions(&mut self, versions: Vec<SaveVersion>) {
        if self.screen() != Screen::Game {
            return;
        }
        self.versions = versions;
        self.panel = Some(Panel {
            kind: PanelKind::SaveVersions,
            index: 0,
        });
    }

    fn handle_page(&mut self, action: NavAction) -> Vec<Effect> {
        match action {
            NavAction::Options => {
                if let Some(id) = self.page_game().cloned() {
                    return vec![Effect::OpenVersions(id)];
                }
            }
            NavAction::Filter => {
                self.panel = Some(Panel {
                    kind: PanelKind::GameOptions,
                    index: 0,
                });
            }
            NavAction::Back => {
                self.stack.pop();
                self.page = None;
            }
            NavAction::Confirm => {
                let Some(id) = self.page_game().cloned() else {
                    return Vec::new();
                };
                return match &self.running {
                    Some(running) if *running == id => {
                        self.dialog = Some(Dialog {
                            kind: Confirm::QuitGame,
                            confirm_focused: false,
                        });
                        Vec::new()
                    }
                    Some(_) => vec![Effect::AnotherGameRunning],
                    None => vec![Effect::Launch(id)],
                };
            }
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
mod hidden_tests;
#[cfg(test)]
mod launch_tests;
#[cfg(test)]
mod tests;
