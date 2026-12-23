//! Game sheet (Library section): shows one game's labels and, for ROM games, the emulator
//! choice; adds/removes labels through core's `set_label` and stores the chosen emulator in
//! the game's `emulator` attribute (kept across rescans), artwork through `sheet_art`,
//! gamepad settings through `sheet_gamepad`, Proton version through `sheet_proton`.
//! Refreshes the game list after edits.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::rom::{self, attr};
use lico_core::model::{Game, GameId, SourceId, label_uses};
use lico_core::services::{EmulatorProfiles, GameRepository, edit_game, set_label};
use slint::{ComponentHandle, Model, SharedString};

use super::{Library, SheetArt, SheetProton, sheet_gamepad};
use crate::bind::{action, indexed, model, with_arg};
use crate::generated::{DesktopWindow, GameSheet, LibraryPage, SheetLabel};

/// Sheet state kept on the UI thread.
pub struct Sheet {
    games: Arc<dyn GameRepository>,
    profiles: Arc<dyn EmulatorProfiles>,
    library: Rc<RefCell<Library>>,
    art: SheetArt,
    proton: Rc<RefCell<SheetProton>>,
    current: Option<GameId>,
    /// Label names offered by the "existing label" choice (index 0 = "choose…").
    suggestions: Vec<String>,
    /// Profile ids of the emulator choice (index 0 = automatic).
    emulators: Vec<String>,
}

impl Sheet {
    pub fn new(
        games: Arc<dyn GameRepository>,
        profiles: Arc<dyn EmulatorProfiles>,
        library: Rc<RefCell<Library>>,
        art: SheetArt,
        proton: Rc<RefCell<SheetProton>>,
    ) -> Self {
        Self {
            games,
            profiles,
            library,
            art,
            proton,
            current: None,
            suggestions: Vec::new(),
            emulators: Vec::new(),
        }
    }

    /// Connects the sheet callbacks and the game list's "open" callback.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        let sheet = ui.global::<GameSheet>();
        sheet.on_add_label(action(this, ui, Self::add_label));
        sheet.on_add_suggestion(action(this, ui, Self::add_suggestion));
        sheet.on_edit_launch(action(this, ui, Self::edit_launch));
        sheet.on_close(action(this, ui, Self::close));
        sheet.on_remove_label(indexed(this, ui, Self::remove_label));
        sheet.on_pick_art(with_arg(this, ui, |s, ui, index| {
            if let Some(id) = s.current.clone() {
                s.art.pick(ui, id, index);
            }
        }));
        sheet.on_art_changed(action(this, ui, Self::show));
        sheet.on_reset_art(with_arg(this, ui, Self::reset_art));
        sheet.on_emulator_changed(indexed(this, ui, Self::choose_emulator));
        sheet.on_support_changed(with_arg(this, ui, |s, ui, choice| {
            s.edit(ui, |g| sheet_gamepad::correct(g, choice));
        }));
        sheet.on_play_with_changed(with_arg(this, ui, |s, ui, choice| {
            s.edit(ui, |g| sheet_gamepad::choose(g, choice));
        }));
        ui.global::<LibraryPage>()
            .on_open(indexed(this, ui, Self::open_row));
    }

    /// Changes the stored game, then refreshes the list and the sheet.
    fn edit(&mut self, ui: &DesktopWindow, change: impl FnOnce(&mut Game)) {
        let Some(id) = self.current.clone() else {
            return;
        };
        if let Err(err) = edit_game(self.games.as_ref(), &id, change) {
            return self.failed(ui, &err.to_string());
        }
        self.library.borrow_mut().reload(ui);
        self.show(ui);
    }

    fn reset_art(&mut self, ui: &DesktopWindow, index: i32) {
        let Some(id) = self.current.clone() else {
            return;
        };
        match self.art.reset(&id, index) {
            Ok(()) => self.show(ui),
            Err(err) => self.failed(ui, &err),
        }
    }

    fn open_row(&mut self, ui: &DesktopWindow, row: usize) {
        let id = self.library.borrow().game_at(row).cloned();
        if let Some(id) = id {
            self.current = Some(id);
            ui.global::<GameSheet>().set_new_label(SharedString::new());
            self.show(ui);
        }
    }

    /// Fills the sheet from the stored game (closes it if the game is gone).
    fn show(&mut self, ui: &DesktopWindow) {
        let sheet = ui.global::<GameSheet>();
        let game = self
            .current
            .as_ref()
            .and_then(|id| match self.games.game(id) {
                Ok(game) => game,
                Err(err) => {
                    tracing::error!(%err, "cannot read the game");
                    None
                }
            });
        let Some(game) = game else {
            self.close(ui);
            return;
        };
        sheet.set_title(game.title.as_str().into());
        sheet.set_source(game.source.as_str().into());
        sheet.set_file(game.attribute(attr::ROM_FILE).unwrap_or_default().into());
        sheet.set_editable(game.source == SourceId::NATIVE);
        let labels: Vec<SheetLabel> = game
            .labels
            .iter()
            .map(|l| SheetLabel {
                name: l.name.as_str().into(),
                auto: l.kind == lico_core::model::LabelKind::Auto,
            })
            .collect();
        sheet.set_labels(model(labels));
        self.art.show(ui, &game);
        sheet_gamepad::show(&sheet, &game);
        self.proton.borrow_mut().open(ui, &game);

        let all = self.games.games().unwrap_or_default();
        self.suggestions = std::iter::once(String::new())
            .chain(
                label_uses(&all)
                    .into_iter()
                    .filter(|l| !game.labels.contains(&l.name))
                    .map(|l| l.name),
            )
            .collect();
        let choose = sheet.get_choose_label();
        let names: Vec<SharedString> = self
            .suggestions
            .iter()
            .enumerate()
            .map(|(i, n)| if i == 0 { choose.clone() } else { n.into() })
            .collect();
        sheet.set_suggestions(model(names));
        sheet.set_suggestion_index(0);

        let ids: Vec<String> = rom::emulators_of(&game)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let profiles = self.profiles.load().unwrap_or_default();
        self.emulators = if game.source == SourceId::EMULATOR && !ids.is_empty() {
            std::iter::once(String::new()).chain(ids).collect()
        } else {
            Vec::new()
        };
        let options: Vec<SharedString> = self
            .emulators
            .iter()
            .enumerate()
            .map(|(i, id)| match (i, profiles.get(id)) {
                (0, _) => sheet.get_automatic(),
                (_, Some(p)) => p.name.as_str().into(),
                (_, None) => id.as_str().into(),
            })
            .collect();
        sheet.set_emulators(model(options));
        let chosen = game.attribute(attr::EMULATOR);
        let index = self
            .emulators
            .iter()
            .position(|id| Some(id.as_str()) == chosen)
            .unwrap_or(0);
        sheet.set_emulator_index(i32::try_from(index).unwrap_or(0));
        sheet.set_status(0);
        sheet.set_open(true);
    }

    fn set(&mut self, ui: &DesktopWindow, name: &str, on: bool) {
        let Some(id) = self.current.clone() else {
            return;
        };
        match set_label(self.games.as_ref(), &id, name, on) {
            Ok(_) => tracing::info!(game = %id, name, on, "label changed"),
            Err(err) => return self.failed(ui, &err.to_string()),
        }
        self.library.borrow_mut().reload(ui);
        self.show(ui);
    }

    fn add_label(&mut self, ui: &DesktopWindow) {
        let sheet = ui.global::<GameSheet>();
        let name = sheet.get_new_label().to_string();
        if name.trim().is_empty() {
            return;
        }
        sheet.set_new_label(SharedString::new());
        self.set(ui, &name, true);
    }

    fn add_suggestion(&mut self, ui: &DesktopWindow) {
        let index = usize::try_from(ui.global::<GameSheet>().get_suggestion_index()).unwrap_or(0);
        if let Some(name) = self.suggestions.get(index).filter(|_| index > 0).cloned() {
            self.set(ui, &name, true);
        }
    }

    fn remove_label(&mut self, ui: &DesktopWindow, index: usize) {
        let name = ui
            .global::<GameSheet>()
            .get_labels()
            .row_data(index)
            .map(|l| l.name.to_string());
        if let Some(name) = name {
            self.set(ui, &name, false);
        }
    }

    /// Stores the emulator choice (index 0 = automatic: the attribute is removed).
    fn choose_emulator(&mut self, ui: &DesktopWindow, index: usize) {
        let Some(id) = self.current.clone() else {
            return;
        };
        let Ok(Some(mut game)) = self.games.game(&id) else {
            return;
        };
        match self.emulators.get(index).filter(|_| index > 0) {
            Some(profile) => game
                .attributes
                .insert(attr::EMULATOR.into(), profile.clone()),
            None => game.attributes.remove(attr::EMULATOR),
        };
        if let Err(err) = self.games.upsert_game(&game) {
            return self.failed(ui, &err.to_string());
        }
        tracing::info!(game = %id, emulator = game.attribute(attr::EMULATOR), "emulator chosen");
    }

    fn edit_launch(&mut self, ui: &DesktopWindow) {
        if let Some(id) = self.current.clone() {
            self.close(ui);
            self.library.borrow_mut().edit(ui, &id);
        }
    }

    fn close(&mut self, ui: &DesktopWindow) {
        self.current = None;
        ui.global::<GameSheet>().set_open(false);
    }

    fn failed(&self, ui: &DesktopWindow, detail: &str) {
        let sheet = ui.global::<GameSheet>();
        sheet.set_status_detail(detail.into());
        sheet.set_status(1);
    }
}
