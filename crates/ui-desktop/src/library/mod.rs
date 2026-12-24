//! Library section: game list (installed games with their labels; a click opens the game sheet,
//! see `sheet`), "Refresh" (rescan of the stores, also used by other sections) and the
//! store-less game editor (fields <-> `NativeForm`, rules in `native_form`).

mod backup;
mod install;
mod native_form;
pub mod program;
mod sheet;
mod sheet_art;
mod sheet_gamepad;
mod sheet_proton;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::{DetectedRunner, Game, GameId, RunnerKind, SourceId, gamepad};
use lico_core::services::{GameRepository, LibraryScanner, Registry, refresh_library};
use slint::{ComponentHandle, SharedString};

use crate::bind::{action, model, with_arg};
use crate::generated::{DesktopWindow, GameRow, LibraryPage};
use crate::picker::{FilePicker, pick_path, start_dir};
pub use backup::BackupPanel;
pub use install::{InstallPanel, InstallServices};
use native_form::{FormError, NativeForm, RunnerChoice, runner_choices};
pub use sheet::Sheet;
pub use sheet_art::{ArtPreview, SheetArt};
pub use sheet_proton::{SheetProton, build as proton_build, download as proton_download};

/// Told that games were added or rescanned: built by the app, must return at once.
pub type LibraryChanged = Arc<dyn Fn() + Send + Sync>;

/// Registers who is told (from any thread) that images or information of games were found.
pub type InfoFound = Arc<dyn Fn(Box<dyn Fn() + Send + Sync>) + Send + Sync>;

/// Editor state kept on the UI thread.
pub struct Library {
    games: Arc<dyn GameRepository>,
    scanners: Arc<Registry<dyn LibraryScanner>>,
    picker: Arc<dyn FilePicker>,
    choices: Vec<RunnerChoice>,
    changed: LibraryChanged,
    list: Vec<Game>,
    /// `Some(None)` = adding a game, `Some(Some(id))` = editing it.
    editing: Option<Option<GameId>>,
}

impl Library {
    pub fn new(
        games: Arc<dyn GameRepository>,
        scanners: Arc<Registry<dyn LibraryScanner>>,
        picker: Arc<dyn FilePicker>,
        runners: &[DetectedRunner],
        changed: LibraryChanged,
    ) -> Self {
        Self {
            games,
            scanners,
            picker,
            choices: runner_choices(runners),
            changed,
            list: Vec::new(),
            editing: None,
        }
    }

    /// Connects the window's library callbacks and shows the games.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        this.borrow().set_runner_options(ui);
        this.borrow_mut().reload(ui);
        let page = ui.global::<LibraryPage>();
        page.on_shown(action(this, ui, Self::reload));
        page.on_refresh(action(this, ui, |s, ui| {
            s.rescan(ui);
        }));
        page.on_add(action(this, ui, Self::add));
        page.on_save(action(this, ui, Self::save));
        page.on_cancel(action(this, ui, Self::cancel));
        page.on_delete(action(this, ui, Self::delete));
        page.on_runner_changed(action(this, ui, |s, ui| s.update_flags(ui)));
        page.on_browse(with_arg(this, ui, |s, ui, field| s.browse(ui, field)));
    }

    fn set_runner_options(&self, ui: &DesktopWindow) {
        let page = ui.global::<LibraryPage>();
        let options: Vec<SharedString> = self
            .choices
            .iter()
            .map(|c| match c {
                RunnerChoice::Native => page.get_runner_native(),
                RunnerChoice::Detected(r) => r.name.as_str().into(),
                RunnerChoice::Manual(RunnerKind::Proton) => page.get_runner_proton_manual(),
                RunnerChoice::Manual(_) => page.get_runner_wine_manual(),
            })
            .collect();
        page.set_runner_options(model(options));
    }

    /// Reads the library again and shows it (section shown, or another section changed it).
    pub fn reload(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<LibraryPage>();
        self.list = self.games.games().unwrap_or_else(|err| {
            tracing::error!(%err, "cannot read the library");
            Vec::new()
        });
        // Uninstalled store games stay in the database (play time, labels) but are not shown.
        self.list.retain(|g| g.installed);
        let rows: Vec<GameRow> = self
            .list
            .iter()
            .map(|g| GameRow {
                title: g.title.as_str().into(),
                source: g.source.as_str().into(),
                hidden: !gamepad::shown_in_console(g),
                labels: g
                    .labels
                    .iter()
                    .map(|l| l.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into(),
            })
            .collect();
        page.set_games(model(rows));
        page.set_editing(self.editing.is_some());
    }

    /// Rescans every source (a few small files: fast enough for the UI thread) and shows the
    /// result; returns whether a source could not be read.
    pub fn rescan(&mut self, ui: &DesktopWindow) -> bool {
        let results = refresh_library(&self.scanners, self.games.as_ref());
        let failed = results.iter().any(|(_, r)| r.is_err());
        ui.global::<LibraryPage>().set_refresh_failed(failed);
        self.reload(ui);
        (self.changed)();
        failed
    }

    /// A game was added by another part of the window: shows it.
    pub fn added(&mut self, ui: &DesktopWindow) {
        self.reload(ui);
        (self.changed)();
    }

    fn add(&mut self, ui: &DesktopWindow) {
        self.editing = Some(None);
        self.show_form(ui, &NativeForm::default());
    }

    /// Opens the editor to add the game started by `program`, already installed.
    pub fn add_program(&mut self, ui: &DesktopWindow, program: &Path) {
        self.editing = Some(None);
        let form = NativeForm::for_program(program, &self.choices);
        self.show_form(ui, &form);
    }

    /// Id of the game shown on row `index`.
    pub fn game_at(&self, index: usize) -> Option<&GameId> {
        self.list.get(index).map(|g| &g.id)
    }

    /// Opens the launch settings editor of the store-less game `id`.
    pub fn edit(&mut self, ui: &DesktopWindow, id: &GameId) {
        let Some(game) = self
            .list
            .iter()
            .find(|g| g.id == *id && g.source == SourceId::NATIVE)
        else {
            return;
        };
        self.editing = Some(Some(game.id.clone()));
        let form = NativeForm::from_game(game, &self.choices);
        self.show_form(ui, &form);
    }

    fn show_form(&self, ui: &DesktopWindow, form: &NativeForm) {
        let page = ui.global::<LibraryPage>();
        page.set_is_new(self.editing == Some(None));
        page.set_title_text(form.title.as_str().into());
        page.set_command(form.command.as_str().into());
        page.set_args(form.args.as_str().into());
        page.set_env(form.env.as_str().into());
        page.set_working_dir(form.working_dir.as_str().into());
        page.set_prefix(form.prefix.as_str().into());
        page.set_runner_path(form.runner_path.as_str().into());
        page.set_runner_index(i32::try_from(form.runner).unwrap_or(0));
        page.set_status(0);
        page.set_confirm_delete(false);
        page.set_editing(true);
        self.update_flags(ui);
    }

    fn read_form(ui: &DesktopWindow) -> NativeForm {
        let page = ui.global::<LibraryPage>();
        NativeForm {
            title: page.get_title_text().into(),
            command: page.get_command().into(),
            args: page.get_args().into(),
            env: page.get_env().into(),
            working_dir: page.get_working_dir().into(),
            prefix: page.get_prefix().into(),
            runner: usize::try_from(page.get_runner_index()).unwrap_or(0),
            runner_path: page.get_runner_path().into(),
        }
    }

    fn update_flags(&self, ui: &DesktopWindow) {
        let page = ui.global::<LibraryPage>();
        let form = Self::read_form(ui);
        page.set_show_runner_path(form.needs_runner_path(&self.choices));
        page.set_show_prefix(form.uses_prefix(&self.choices));
    }

    fn save(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<LibraryPage>();
        let Some(editing) = self.editing.clone() else {
            return;
        };
        let existing = editing.and_then(|id| self.list.iter().find(|g| g.id == id).cloned());
        let taken: Vec<GameId> = self.list.iter().map(|g| g.id.clone()).collect();
        let mut game = match Self::read_form(ui).to_game(existing.as_ref(), &self.choices, &taken) {
            Ok(game) => game,
            Err(err) => {
                let (code, detail) = match err {
                    FormError::NoTitle => (1, String::new()),
                    FormError::NoCommand => (2, String::new()),
                    FormError::NoRunnerPath => (3, String::new()),
                    FormError::BadArgs(d) => (4, d),
                    FormError::BadEnv(d) => (5, d),
                };
                page.set_status_detail(detail.into());
                page.set_status(code);
                return;
            }
        };
        if existing.is_some_and(|old| old.title != game.title) {
            // The support was looked up by title: ask again with the new one.
            game.attributes.remove(gamepad::attr::DETECTED);
            game.attributes.remove(gamepad::attr::CHECKED);
        }
        if let Err(err) = self.games.upsert_game(&game) {
            page.set_status_detail(err.to_string().into());
            page.set_status(7);
            return;
        }
        tracing::info!(game = %game.id, "store-less game saved");
        (self.changed)();
        self.editing = None;
        self.reload(ui);
    }

    fn cancel(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<LibraryPage>();
        self.editing = None;
        page.set_editing(false);
    }

    fn delete(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<LibraryPage>();
        if let Some(Some(id)) = self.editing.clone() {
            match self.games.delete_game(&id) {
                Ok(_) => tracing::info!(game = %id, "store-less game deleted"),
                Err(err) => {
                    page.set_status_detail(err.to_string().into());
                    page.set_status(7);
                    return;
                }
            }
        }
        self.editing = None;
        self.reload(ui);
    }

    /// Opens a file dialog for field 0 executable, 1 runner, 2 working dir, 3 prefix.
    fn browse(&self, ui: &DesktopWindow, field: i32) {
        let page = ui.global::<LibraryPage>();
        let form = Self::read_form(ui);
        let proton = matches!(
            self.choices.get(form.runner),
            Some(RunnerChoice::Manual(RunnerKind::Proton))
        );
        let (title, directory, current) = match field {
            0 => (page.get_pick_executable(), false, &form.command),
            1 if proton => (page.get_pick_proton(), true, &form.runner_path),
            1 => (page.get_pick_wine(), false, &form.runner_path),
            2 => (page.get_pick_folder(), true, &form.working_dir),
            _ => (page.get_pick_folder(), true, &form.prefix),
        };
        let start = start_dir(current).or_else(|| start_dir(&form.command));
        pick_path(
            ui,
            &self.picker,
            &title,
            directory,
            start,
            move |ui, answer| {
                let page = ui.global::<LibraryPage>();
                let Ok(path) = answer else {
                    page.set_status(6);
                    return;
                };
                let text: SharedString = path.to_string_lossy().as_ref().into();
                match field {
                    0 => page.set_command(text),
                    1 => page.set_runner_path(text),
                    2 => page.set_working_dir(text),
                    _ => page.set_prefix(text),
                }
            },
        );
    }
}
