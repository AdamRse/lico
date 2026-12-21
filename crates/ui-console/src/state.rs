//! Console navigation state machine: screen stack, focus (filters, recent row, grid, game page),
//! side panel (sort and filter, or the labels of the game shown), global menu and confirmation
//! dialog. `State::handle` turns a `NavAction` into focus changes
//! and `Effect`s for the shell. Pure logic (no Slint, no I/O) so every path is unit-tested.

use input::NavAction;
use lico_core::model::{GameId, SortOrder, Tag};
use lico_core::services::PowerAction;

use crate::library::Library;

/// Cards per grid line (user choice, step 09).
pub const GRID_COLUMNS: usize = 6;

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
    Desktop,
    Suspend,
    Reboot,
    PowerOff,
}

/// Actions that need a confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    QuitGame,
    Power(PowerAction),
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
    /// Library: sort order and tags to filter by.
    Filters,
    /// Game page: labels of the game, to tick or untick.
    GameLabels,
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
    Tag(Tag),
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
    /// Add (`on`) or remove a label on a game, then reload the library.
    SetLabel {
        game: GameId,
        name: String,
        on: bool,
    },
}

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
    pub running: Option<GameId>,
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
            running: None,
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

    /// Index in `library.entries` of the focused card, if a card is focused.
    pub fn focused_entry(&self) -> Option<usize> {
        match self.zone {
            Zone::Recents => self.library.recents.get(self.index).copied(),
            Zone::Grid => self.library.visible.get(self.index).copied(),
            Zone::Filters => None,
        }
    }

    /// Handles one navigation action.
    pub fn handle(&mut self, action: NavAction) -> Vec<Effect> {
        if action == NavAction::EmergencyExit {
            return vec![Effect::Exit];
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
        if self.panel.is_some() {
            return self.handle_panel(action);
        }
        match self.screen() {
            Screen::Library => self.handle_library(action),
            Screen::Game => self.handle_page(action),
            Screen::Settings => {
                if action == NavAction::Back {
                    self.stack.pop();
                }
                Vec::new()
            }
        }
    }

    /// Lines of the open panel (empty when none).
    pub fn panel_items(&self) -> Vec<PanelItem> {
        match self.panel.map(|p| p.kind) {
            Some(PanelKind::Filters) => SortOrder::ALL
                .into_iter()
                .map(PanelItem::Sort)
                .chain(self.library.panel_tags().into_iter().map(PanelItem::Tag))
                .collect(),
            Some(PanelKind::GameLabels) => self
                .library
                .labels
                .iter()
                .map(|l| PanelItem::Tag(l.tag()))
                .collect(),
            None => Vec::new(),
        }
    }

    /// Whether panel line `item` is ticked (current sort, ticked tag, label of the game).
    pub fn panel_checked(&self, item: &PanelItem) -> bool {
        match (self.panel.map(|p| p.kind), item) {
            (_, PanelItem::Sort(order)) => self.library.sort == *order,
            (Some(PanelKind::GameLabels), PanelItem::Tag(Tag::Label(key))) => self
                .page
                .and_then(|i| self.library.entries.get(i))
                .is_some_and(|e| e.game.labels.contains(key)),
            (_, PanelItem::Tag(tag)) => self.library.selected.contains(tag),
        }
    }

    /// Mouse click on panel line `index` (or outside the panel: `None` closes it).
    pub fn click_panel(&mut self, index: Option<usize>) -> Vec<Effect> {
        if self.dialog.is_some() || self.menu.is_some() {
            return Vec::new();
        }
        match (index, &mut self.panel) {
            (Some(i), Some(panel)) => {
                panel.index = i;
                self.clamp_panel();
                self.handle(NavAction::Confirm)
            }
            _ => {
                self.panel = None;
                Vec::new()
            }
        }
    }

    /// Mouse click on a card or chip: focus it, then confirm.
    pub fn click(&mut self, zone: Zone, index: usize) -> Vec<Effect> {
        if self.dialog.is_some()
            || self.menu.is_some()
            || self.panel.is_some()
            || self.screen() != Screen::Library
        {
            return Vec::new();
        }
        self.zone = zone;
        self.index = index;
        self.clamp_focus();
        self.handle(NavAction::Confirm)
    }

    /// Opens the global menu (also from a remote `menu` command).
    pub fn open_menu(&mut self) {
        let mut items = vec![MenuItem::Library, MenuItem::Settings];
        if self.running.is_some() {
            items.push(MenuItem::QuitGame);
        }
        items.extend([
            MenuItem::Desktop,
            MenuItem::Suspend,
            MenuItem::Reboot,
            MenuItem::PowerOff,
        ]);
        self.menu = Some(Menu { items, index: 0 });
    }

    /// The running game changed (started, ended). Closes a now pointless "quit game" dialog.
    pub fn set_running(&mut self, game: Option<GameId>) {
        self.running = game;
        if self.running.is_none() && self.dialog.map(|d| d.kind) == Some(Confirm::QuitGame) {
            self.dialog = None;
        }
        if self.menu.is_some() {
            let index = self.menu.as_ref().map_or(0, |m| m.index);
            self.open_menu();
            if let Some(menu) = &mut self.menu {
                menu.index = index.min(menu.items.len() - 1);
            }
        }
    }

    /// Whether gamepad navigation should be paused (a game runs and lico shows no overlay).
    pub fn navigation_paused(&self) -> bool {
        self.running.is_some() && self.menu.is_none() && self.dialog.is_none()
    }

    fn handle_dialog(&mut self, action: NavAction) -> Vec<Effect> {
        let Some(dialog) = &mut self.dialog else {
            return Vec::new();
        };
        match action {
            NavAction::Left => dialog.confirm_focused = false,
            NavAction::Right => dialog.confirm_focused = true,
            NavAction::Back | NavAction::Guide => self.dialog = None,
            NavAction::Confirm => {
                let dialog = *dialog;
                self.dialog = None;
                if dialog.confirm_focused {
                    self.menu = None;
                    return vec![match dialog.kind {
                        Confirm::QuitGame => Effect::QuitGame,
                        Confirm::Power(p) => Effect::Power(p),
                    }];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn handle_menu(&mut self, action: NavAction) -> Vec<Effect> {
        let Some(menu) = &mut self.menu else {
            return Vec::new();
        };
        match action {
            NavAction::Up => menu.index = menu.index.saturating_sub(1),
            NavAction::Down => menu.index = (menu.index + 1).min(menu.items.len() - 1),
            NavAction::Back | NavAction::Guide | NavAction::Menu => self.menu = None,
            NavAction::Confirm => {
                let item = menu.items[menu.index];
                return self.activate_menu(item);
            }
            _ => {}
        }
        Vec::new()
    }

    fn activate_menu(&mut self, item: MenuItem) -> Vec<Effect> {
        let confirm = |kind| {
            Some(Dialog {
                kind,
                confirm_focused: false,
            })
        };
        match item {
            MenuItem::Library => {
                self.menu = None;
                self.stack.truncate(1);
                self.page = None;
            }
            MenuItem::Settings => {
                self.menu = None;
                if self.screen() != Screen::Settings {
                    self.stack.push(Screen::Settings);
                }
            }
            MenuItem::QuitGame => self.dialog = confirm(Confirm::QuitGame),
            MenuItem::Desktop => return vec![Effect::Exit],
            MenuItem::Suspend => self.dialog = confirm(Confirm::Power(PowerAction::Suspend)),
            MenuItem::Reboot => self.dialog = confirm(Confirm::Power(PowerAction::Reboot)),
            MenuItem::PowerOff => self.dialog = confirm(Confirm::Power(PowerAction::PowerOff)),
        }
        Vec::new()
    }

    fn handle_panel(&mut self, action: NavAction) -> Vec<Effect> {
        let Some(panel) = self.panel else {
            return Vec::new();
        };
        let items = self.panel_items();
        match action {
            NavAction::Up => self.set_panel_index(panel.index.saturating_sub(1)),
            NavAction::Down => self.set_panel_index(panel.index + 1),
            NavAction::Back | NavAction::Filter => self.panel = None,
            NavAction::Options if panel.kind == PanelKind::Filters => {
                self.library.clear_tags();
                self.clamp_focus();
            }
            NavAction::Confirm => match (panel.kind, items.get(panel.index)) {
                (_, Some(PanelItem::Sort(order))) => {
                    self.library.set_sort(*order);
                    return vec![Effect::SaveSort(*order)];
                }
                (PanelKind::Filters, Some(PanelItem::Tag(tag))) => {
                    self.library.toggle_tag(tag);
                    self.clamp_focus();
                }
                (PanelKind::GameLabels, Some(item @ PanelItem::Tag(_))) => {
                    let on = !self.panel_checked(item);
                    let label = self.library.labels.get(panel.index);
                    if let (Some(game), Some(label)) = (self.page_game().cloned(), label) {
                        let name = label.name.clone();
                        return vec![Effect::SetLabel { game, name, on }];
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Vec::new()
    }

    fn set_panel_index(&mut self, index: usize) {
        if let Some(panel) = &mut self.panel {
            panel.index = index;
        }
        self.clamp_panel();
    }

    /// Keeps the panel focus on an existing line after lists changed.
    fn clamp_panel(&mut self) {
        let len = self.panel_items().len();
        if let Some(panel) = &mut self.panel {
            panel.index = panel.index.min(len.saturating_sub(1));
        }
    }

    fn handle_page(&mut self, action: NavAction) -> Vec<Effect> {
        match action {
            NavAction::Filter => {
                self.panel = Some(Panel {
                    kind: PanelKind::GameLabels,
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

    fn handle_library(&mut self, action: NavAction) -> Vec<Effect> {
        let filters = self.library.filters.len();
        match action {
            NavAction::Previous | NavAction::Next => {
                let current = self.library.active_filter;
                let next = if action == NavAction::Next {
                    (current + 1) % filters.max(1)
                } else {
                    (current + filters.max(1) - 1) % filters.max(1)
                };
                self.select_filter(next);
            }
            NavAction::Filter => {
                self.panel = Some(Panel {
                    kind: PanelKind::Filters,
                    index: 0,
                });
            }
            NavAction::Confirm => match self.zone {
                Zone::Filters => self.select_filter(self.index),
                Zone::Recents | Zone::Grid => {
                    if let Some(entry) = self.focused_entry() {
                        self.page = Some(entry);
                        self.stack.push(Screen::Game);
                    }
                }
            },
            NavAction::Left | NavAction::Right | NavAction::Up | NavAction::Down => {
                self.move_focus(action);
            }
            _ => {}
        }
        Vec::new()
    }

    /// Activates a filter; the grid focus goes back to its first game.
    fn select_filter(&mut self, index: usize) {
        self.library.set_filter(index);
        if self.zone == Zone::Filters {
            self.index = self.library.active_filter;
        } else if self.zone == Zone::Grid {
            self.index = 0;
            self.clamp_focus();
        }
    }

    fn move_focus(&mut self, action: NavAction) {
        let filters = self.library.filters.len();
        let recents = self.library.recents.len();
        let grid = self.library.visible.len();
        let col = self.index % GRID_COLUMNS;
        match (self.zone, action) {
            (Zone::Filters, NavAction::Left) | (Zone::Recents, NavAction::Left) => {
                self.index = self.index.saturating_sub(1);
            }
            (Zone::Grid, NavAction::Left) if col > 0 => self.index -= 1,
            (Zone::Filters, NavAction::Right) => self.index = (self.index + 1).min(filters - 1),
            (Zone::Recents, NavAction::Right) => self.index = (self.index + 1).min(recents - 1),
            (Zone::Grid, NavAction::Right) if col + 1 < GRID_COLUMNS && self.index + 1 < grid => {
                self.index += 1;
            }
            (Zone::Filters, NavAction::Down) if recents > 0 => self.zone = Zone::Recents,
            (Zone::Filters, NavAction::Down) | (Zone::Recents, NavAction::Down) if grid > 0 => {
                self.zone = Zone::Grid;
                self.index = self.index.min(GRID_COLUMNS - 1).min(grid - 1);
            }
            (Zone::Grid, NavAction::Down) => {
                let row_start = self.index - col;
                if row_start + GRID_COLUMNS < grid {
                    self.index = (self.index + GRID_COLUMNS).min(grid - 1);
                }
            }
            (Zone::Grid, NavAction::Up) if self.index >= GRID_COLUMNS => {
                self.index -= GRID_COLUMNS;
            }
            (Zone::Grid, NavAction::Up) if recents > 0 => {
                self.zone = Zone::Recents;
                self.index = col.min(recents - 1);
            }
            (Zone::Grid, NavAction::Up) | (Zone::Recents, NavAction::Up) => {
                self.zone = Zone::Filters;
                self.index = self.library.active_filter;
            }
            _ => {}
        }
        self.clamp_focus();
    }

    fn default_zone(&self) -> Zone {
        if !self.library.recents.is_empty() {
            Zone::Recents
        } else if !self.library.visible.is_empty() {
            Zone::Grid
        } else {
            Zone::Filters
        }
    }

    /// Keeps the focus on an existing element after lists changed.
    fn clamp_focus(&mut self) {
        let len = match self.zone {
            Zone::Filters => self.library.filters.len(),
            Zone::Recents => self.library.recents.len(),
            Zone::Grid => self.library.visible.len(),
        };
        if len == 0 {
            self.zone = self.default_zone();
            self.index = if self.zone == Zone::Filters {
                self.library.active_filter
            } else {
                0
            };
        } else {
            self.index = self.index.min(len - 1);
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
