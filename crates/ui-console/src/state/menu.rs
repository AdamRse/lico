//! Global (Guide) menu and confirmation dialog part of the console state machine.

use input::NavAction;
use lico_core::services::PowerAction;

use super::{Confirm, Dialog, Effect, Menu, MenuItem, Screen, State};

impl State {
    /// Opens the global menu (also from a remote `menu` command).
    pub fn open_menu(&mut self) {
        self.intro = false;
        // The loading screen covers the others: no point in offering them.
        let mut items = if self.launch.is_some() {
            vec![MenuItem::CancelLaunch]
        } else {
            vec![MenuItem::Library, MenuItem::Settings]
        };
        if self.running.is_some() && self.launch.is_none() {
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

    pub(super) fn handle_dialog(&mut self, action: NavAction) -> Vec<Effect> {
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
                    return match dialog.kind {
                        Confirm::QuitGame => vec![Effect::QuitGame],
                        Confirm::CancelLaunch => self.cancel_launch(),
                        Confirm::Power(p) => vec![Effect::Power(p)],
                        Confirm::Restore(i) => {
                            self.panel = None;
                            match (self.page_game().cloned(), self.versions.get(i)) {
                                (Some(game), Some(v)) => vec![Effect::Restore {
                                    game,
                                    version: v.id,
                                }],
                                _ => Vec::new(),
                            }
                        }
                    };
                }
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn handle_menu(&mut self, action: NavAction) -> Vec<Effect> {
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
            MenuItem::CancelLaunch => self.dialog = confirm(Confirm::CancelLaunch),
            MenuItem::Desktop => return vec![Effect::Exit],
            MenuItem::Suspend => self.dialog = confirm(Confirm::Power(PowerAction::Suspend)),
            MenuItem::Reboot => self.dialog = confirm(Confirm::Power(PowerAction::Reboot)),
            MenuItem::PowerOff => self.dialog = confirm(Confirm::Power(PowerAction::PowerOff)),
        }
        Vec::new()
    }
}
