//! Library screen part of the console state machine: focus moves between the filter chips, the
//! recent row and the grid, filter selection, opening a game page.

use input::NavAction;

use super::{Effect, GRID_COLUMNS, Panel, PanelKind, Screen, State, Zone};

impl State {
    /// Index in `library.entries` of the focused card, if a card is focused.
    pub fn focused_entry(&self) -> Option<usize> {
        match self.zone {
            Zone::Recents => self.library.recents.get(self.index).copied(),
            Zone::Grid => self.library.visible.get(self.index).copied(),
            Zone::Filters => None,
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

    pub(super) fn handle_library(&mut self, action: NavAction) -> Vec<Effect> {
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

    pub(super) fn default_zone(&self) -> Zone {
        if !self.library.recents.is_empty() {
            Zone::Recents
        } else if !self.library.visible.is_empty() {
            Zone::Grid
        } else {
            Zone::Filters
        }
    }

    /// Keeps the focus on an existing element after lists changed.
    pub(super) fn clamp_focus(&mut self) {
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
