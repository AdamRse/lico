//! Side panel part of the console state machine: lines of the "sort and filter" panel and of
//! the game options (play with, labels) and save versions panels, their ticks, and the actions on them (sort, tick a
//! tag, show hidden games, set a label, restore a version).

use input::NavAction;
use lico_core::model::{PlayWith, SortOrder, Tag, gamepad};

use super::{Confirm, Dialog, Effect, PanelItem, PanelKind, State};

/// "Play with" lines at the top of the game options panel.
const PLAY_WITH: [Option<PlayWith>; 3] = [None, Some(PlayWith::Gamepad), Some(PlayWith::Keyboard)];

impl State {
    /// Lines of the open panel (empty when none).
    pub fn panel_items(&self) -> Vec<PanelItem> {
        match self.panel.map(|p| p.kind) {
            Some(PanelKind::Filters) => SortOrder::ALL
                .into_iter()
                .map(PanelItem::Sort)
                .chain([PanelItem::ShowHidden])
                .chain(self.library.panel_tags().into_iter().map(PanelItem::Tag))
                .collect(),
            Some(PanelKind::GameOptions) => PLAY_WITH
                .into_iter()
                .map(PanelItem::PlayWith)
                .chain(self.library.labels.iter().map(|l| PanelItem::Tag(l.tag())))
                .collect(),
            Some(PanelKind::SaveVersions) => {
                (0..self.versions.len()).map(PanelItem::Version).collect()
            }
            None => Vec::new(),
        }
    }

    /// Whether panel line `item` is ticked (current sort, ticked tag, label of the game).
    pub fn panel_checked(&self, item: &PanelItem) -> bool {
        match (self.panel.map(|p| p.kind), item) {
            (_, PanelItem::Sort(order)) => self.library.sort == *order,
            (Some(PanelKind::GameOptions), PanelItem::Tag(Tag::Label(key))) => self
                .page
                .and_then(|i| self.library.entries.get(i))
                .is_some_and(|e| e.game.labels.contains(key)),
            (_, PanelItem::Tag(tag)) => self.library.selected.contains(tag),
            (_, PanelItem::ShowHidden) => self.library.show_hidden,
            (_, PanelItem::PlayWith(choice)) => self
                .page
                .and_then(|i| self.library.entries.get(i))
                .is_some_and(|e| gamepad::play_with(&e.game) == *choice),
            (_, PanelItem::Version(_)) => false,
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

    pub(super) fn handle_panel(&mut self, action: NavAction) -> Vec<Effect> {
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
                (_, Some(PanelItem::ShowHidden)) => {
                    self.library.toggle_hidden();
                    self.clamp_focus();
                }
                (_, Some(PanelItem::PlayWith(choice))) => {
                    if let Some(game) = self.page_game().cloned() {
                        let choice = *choice;
                        return vec![Effect::SetPlayWith { game, choice }];
                    }
                }
                (PanelKind::Filters, Some(PanelItem::Tag(tag))) => {
                    self.library.toggle_tag(tag);
                    self.clamp_focus();
                }
                (PanelKind::GameOptions, Some(item @ PanelItem::Tag(_))) => {
                    let on = !self.panel_checked(item);
                    let label = panel
                        .index
                        .checked_sub(PLAY_WITH.len())
                        .and_then(|i| self.library.labels.get(i));
                    if let (Some(game), Some(label)) = (self.page_game().cloned(), label) {
                        let name = label.name.clone();
                        return vec![Effect::SetLabel { game, name, on }];
                    }
                }
                (_, Some(PanelItem::Version(i))) => {
                    self.dialog = Some(Dialog {
                        kind: Confirm::Restore(*i),
                        confirm_focused: false,
                    });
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
    pub(super) fn clamp_panel(&mut self) {
        let len = self.panel_items().len();
        if let Some(panel) = &mut self.panel {
            panel.index = panel.index.min(len.saturating_sub(1));
        }
    }
}
