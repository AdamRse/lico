//! Library section glue: game list (installed games with their labels; a click opens the game
//! sheet, see `game_sheet.rs`), "Refresh" (rescan of the stores through `refresh_library`), and
//! the store-less game editor (fields <-> `NativeForm`,
//! save/delete through `GameRepository`, file dialogs run in a thread so the window stays
//! responsive). Rules live in `native_form.rs`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::{DetectedRunner, Game, GameId, RunnerKind, SourceId};
use lico_core::services::{GameRepository, LibraryScanner, Registry, refresh_library};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::generated::{DesktopWindow, GameRow, Labels};
use crate::native_form::{FormError, NativeForm, RunnerChoice, runner_choices};

/// Opens the desktop's file dialog.
pub trait FilePicker: Send + Sync {
    /// `Ok(None)` = cancelled; `Err` = no dialog program available.
    fn pick(
        &self,
        title: &str,
        directory: bool,
        start: Option<&Path>,
    ) -> Result<Option<PathBuf>, String>;
}

/// Editor state kept on the UI thread.
pub struct Library {
    games: Arc<dyn GameRepository>,
    scanners: Arc<Registry<dyn LibraryScanner>>,
    picker: Arc<dyn FilePicker>,
    choices: Vec<RunnerChoice>,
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
    ) -> Self {
        Self {
            games,
            scanners,
            picker,
            choices: runner_choices(runners),
            list: Vec::new(),
            editing: None,
        }
    }

    /// Connects the window's library callbacks and shows the games.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        this.borrow().set_runner_options(ui);
        this.borrow_mut().refresh(ui);
        let weak = ui.as_weak();
        let on = |f: fn(&mut Library, &DesktopWindow)| {
            let (lib, weak) = (Rc::clone(this), weak.clone());
            move || {
                if let Some(ui) = weak.upgrade() {
                    f(&mut lib.borrow_mut(), &ui);
                }
            }
        };
        ui.on_add_game(on(Library::add));
        ui.on_refresh_library(on(Library::rescan));
        ui.on_save_game(on(Library::save));
        ui.on_cancel_edit(on(Library::cancel));
        ui.on_delete_game(on(Library::delete));
        let (lib, w) = (Rc::clone(this), weak.clone());
        ui.on_runner_changed(move |_| {
            if let Some(ui) = w.upgrade() {
                lib.borrow().update_flags(&ui);
            }
        });
        let (lib, w) = (Rc::clone(this), weak);
        ui.on_browse(move |field| {
            if let Some(ui) = w.upgrade() {
                lib.borrow().browse(&ui, field);
            }
        });
    }

    fn set_runner_options(&self, ui: &DesktopWindow) {
        let labels = ui.global::<Labels>();
        let options: Vec<SharedString> = self
            .choices
            .iter()
            .map(|c| match c {
                RunnerChoice::Native => labels.get_runner_native(),
                RunnerChoice::Detected(r) => r.name.as_str().into(),
                RunnerChoice::Manual(RunnerKind::Proton) => labels.get_runner_proton_manual(),
                RunnerChoice::Manual(_) => labels.get_runner_wine_manual(),
            })
            .collect();
        ui.set_runner_options(ModelRc::from(Rc::new(VecModel::from(options))));
    }

    /// Reads the library again and shows it (after another section changed it).
    pub fn reload(&mut self, ui: &DesktopWindow) {
        self.refresh(ui);
    }

    fn refresh(&mut self, ui: &DesktopWindow) {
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
                labels: g
                    .labels
                    .iter()
                    .map(|l| l.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into(),
            })
            .collect();
        ui.set_games(ModelRc::from(Rc::new(VecModel::from(rows))));
        ui.set_editing(self.editing.is_some());
    }

    /// Rescans the stores (a few small files: fast enough for the UI thread) and shows the result.
    fn rescan(&mut self, ui: &DesktopWindow) {
        let results = refresh_library(&self.scanners, self.games.as_ref());
        ui.set_library_refresh_failed(results.iter().any(|(_, r)| r.is_err()));
        self.refresh(ui);
    }

    fn add(&mut self, ui: &DesktopWindow) {
        self.editing = Some(None);
        self.show_form(ui, &NativeForm::default());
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
        ui.set_is_new(self.editing == Some(None));
        ui.set_title_text(form.title.as_str().into());
        ui.set_command(form.command.as_str().into());
        ui.set_args(form.args.as_str().into());
        ui.set_env(form.env.as_str().into());
        ui.set_working_dir(form.working_dir.as_str().into());
        ui.set_prefix(form.prefix.as_str().into());
        ui.set_runner_path(form.runner_path.as_str().into());
        ui.set_runner_index(i32::try_from(form.runner).unwrap_or(0));
        ui.set_editor_status(0);
        ui.set_confirm_delete(false);
        ui.set_editing(true);
        self.update_flags(ui);
    }

    fn read_form(ui: &DesktopWindow) -> NativeForm {
        NativeForm {
            title: ui.get_title_text().into(),
            command: ui.get_command().into(),
            args: ui.get_args().into(),
            env: ui.get_env().into(),
            working_dir: ui.get_working_dir().into(),
            prefix: ui.get_prefix().into(),
            runner: usize::try_from(ui.get_runner_index()).unwrap_or(0),
            runner_path: ui.get_runner_path().into(),
        }
    }

    fn update_flags(&self, ui: &DesktopWindow) {
        let form = Self::read_form(ui);
        ui.set_show_runner_path(form.needs_runner_path(&self.choices));
        ui.set_show_prefix(form.uses_prefix(&self.choices));
    }

    fn save(&mut self, ui: &DesktopWindow) {
        let Some(editing) = self.editing.clone() else {
            return;
        };
        let existing = editing.and_then(|id| self.list.iter().find(|g| g.id == id).cloned());
        let taken: Vec<GameId> = self.list.iter().map(|g| g.id.clone()).collect();
        let game = match Self::read_form(ui).to_game(existing.as_ref(), &self.choices, &taken) {
            Ok(game) => game,
            Err(err) => {
                let (code, detail) = match err {
                    FormError::NoTitle => (1, String::new()),
                    FormError::NoCommand => (2, String::new()),
                    FormError::NoRunnerPath => (3, String::new()),
                    FormError::BadArgs(d) => (4, d),
                    FormError::BadEnv(d) => (5, d),
                };
                ui.set_editor_status_detail(detail.into());
                ui.set_editor_status(code);
                return;
            }
        };
        if let Err(err) = self.games.upsert_game(&game) {
            ui.set_editor_status_detail(err.to_string().into());
            ui.set_editor_status(7);
            return;
        }
        tracing::info!(game = %game.id, "store-less game saved");
        self.editing = None;
        self.refresh(ui);
    }

    fn cancel(&mut self, ui: &DesktopWindow) {
        self.editing = None;
        ui.set_editing(false);
    }

    fn delete(&mut self, ui: &DesktopWindow) {
        if let Some(Some(id)) = self.editing.clone() {
            match self.games.delete_game(&id) {
                Ok(_) => tracing::info!(game = %id, "store-less game deleted"),
                Err(err) => {
                    ui.set_editor_status_detail(err.to_string().into());
                    ui.set_editor_status(7);
                    return;
                }
            }
        }
        self.editing = None;
        self.refresh(ui);
    }

    /// Opens a file dialog for field 0 executable, 1 runner, 2 working dir, 3 prefix.
    fn browse(&self, ui: &DesktopWindow, field: i32) {
        let labels = ui.global::<Labels>();
        let form = Self::read_form(ui);
        let proton = matches!(
            self.choices.get(form.runner),
            Some(RunnerChoice::Manual(RunnerKind::Proton))
        );
        let (title, directory, current) = match field {
            0 => (labels.get_pick_executable(), false, &form.command),
            1 if proton => (labels.get_pick_proton(), true, &form.runner_path),
            1 => (labels.get_pick_wine(), false, &form.runner_path),
            2 => (labels.get_pick_folder(), true, &form.working_dir),
            _ => (labels.get_pick_folder(), true, &form.prefix),
        };
        let start = start_dir(current, &form.command);
        let picker = Arc::clone(&self.picker);
        let weak = ui.as_weak();
        let spawned = std::thread::Builder::new()
            .name("lico-file-dialog".into())
            .spawn(move || {
                let result = picker.pick(&title, directory, start.as_deref());
                let _ = weak.upgrade_in_event_loop(move |ui| match result {
                    Ok(Some(path)) => {
                        let text: SharedString = path.to_string_lossy().as_ref().into();
                        match field {
                            0 => ui.set_command(text),
                            1 => ui.set_runner_path(text),
                            2 => ui.set_working_dir(text),
                            _ => ui.set_prefix(text),
                        }
                    }
                    Ok(None) => {}
                    Err(err) => {
                        tracing::warn!(err, "no file dialog");
                        ui.set_editor_status(6);
                    }
                });
            });
        if let Err(err) = spawned {
            tracing::error!(%err, "cannot open the file dialog");
        }
    }
}

/// Folder the dialog opens in: the current value's folder, else the executable's.
fn start_dir(current: &str, command: &str) -> Option<PathBuf> {
    [current, command]
        .iter()
        .map(|p| Path::new(p.trim()))
        .find(|p| p.is_absolute())
        .map(|p| {
            if p.is_dir() {
                p.to_path_buf()
            } else {
                p.parent().unwrap_or(p).to_path_buf()
            }
        })
}
