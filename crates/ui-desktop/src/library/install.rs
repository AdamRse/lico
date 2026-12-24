//! "Add a game" panel (Library section): the file chosen by the user, what lico found from it
//! (`GameInstall::find`), whether the game is already there (then it is installed again, never
//! added twice), the choices of the user. The progress and the result are in `install_run`. Also
//! asks for the copy kept on the NAS (`backup`). Must not know how games are installed.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::programs::is_windows;
use lico_core::model::twin::{self, Newcomer};
use lico_core::model::{DetectedRunner, Game, GameId, InstalledGame, NativeGame, RunnerKind};
use lico_core::services::{
    BackupRequest, DownloadKind, GameBackup, GameInstall, GameRepository, InstallRequest, Package,
    Replaced,
};
use slint::{ComponentHandle, Model, SharedString};

use super::install_run::show_problem;
use super::{ArtPreview, Library};
use crate::bind::{action, count, indexed, model, with_arg};
use crate::generated::{AddonRow, DesktopWindow, InstallPage};
use crate::picker::{FilePicker, pick_path, start_dir};
use crate::settings::SettingsStore;

/// Services of the panel.
pub struct InstallServices {
    pub installer: Option<Arc<dyn GameInstall>>,
    pub backup: Option<Arc<dyn GameBackup>>,
    pub picker: Arc<dyn FilePicker>,
    pub settings: Rc<dyn SettingsStore>,
    pub games: Arc<dyn GameRepository>,
    pub art: ArtPreview,
}

/// Panel state kept on the UI thread.
pub struct InstallPanel {
    pub(super) services: InstallServices,
    pub(super) library: Rc<RefCell<Library>>,
    /// Builds that run Windows games: Proton first, Wine last.
    pub(super) runners: Vec<DetectedRunner>,
    found: Vec<Package>,
    /// The game of the library that the chosen file is, if any.
    known: Option<Game>,
    /// The game just added.
    pub(super) added: Option<GameId>,
    /// Its programs, unless its download told which one starts it.
    pub(super) new_game: Option<InstalledGame>,
    /// First file of the game being installed and saved at the same time.
    pub(super) on_trial: Option<PathBuf>,
}

impl InstallPanel {
    pub fn new(
        services: InstallServices,
        library: Rc<RefCell<Library>>,
        runners: &[DetectedRunner],
    ) -> Self {
        let mut runners = runners.to_vec();
        runners.retain(|r| r.kind != RunnerKind::Native);
        runners.sort_by_key(|r| r.kind != RunnerKind::Proton);
        Self {
            services,
            library,
            runners,
            found: Vec::new(),
            known: None,
            added: None,
            new_game: None,
            on_trial: None,
        }
    }

    /// Connects the panel's callbacks.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        {
            let state = this.borrow();
            page.set_available(state.services.installer.is_some());
            let best = state.runners.first().map(|r| r.name.as_str());
            let automatic = page.invoke_automatic(best.unwrap_or_default().into());
            let names = state.runners.iter().map(|r| r.name.as_str().into());
            let names = std::iter::once(automatic).chain(names);
            page.set_runner_options(model(names.collect::<Vec<SharedString>>()));
            if let Some(installer) = &state.services.installer {
                let weak = ui.as_weak();
                installer.listen(Box::new(move || {
                    // Fails only when the window is closing.
                    let _ = weak.upgrade_in_event_loop(|ui| {
                        ui.global::<InstallPage>().invoke_refresh();
                    });
                }));
            }
        }
        page.on_opened(action(this, ui, |s, ui| {
            // A store may have installed the same game meanwhile.
            s.library.borrow_mut().rescan(ui);
            s.look(ui);
        }));
        page.on_look(action(this, ui, Self::look));
        page.on_game_changed(indexed(this, ui, Self::show_package));
        page.on_title_edited(action(this, ui, Self::compare));
        page.on_browse(with_arg(this, ui, |s, ui, field| s.browse(ui, field)));
        page.on_tick(|index, on, rows| {
            let row = usize::try_from(index).ok();
            if let Some((i, mut addon)) = row.and_then(|i| Some((i, rows.row_data(i)?))) {
                addon.ticked = on;
                rows.set_row_data(i, addon);
            }
        });
        page.on_install(action(this, ui, Self::install));
        page.on_save_only(action(this, ui, |s, ui| s.back_up(ui, false)));
        page.on_keep_changed(action(this, ui, |s, ui| {
            let keep = ui.global::<InstallPage>().get_keep_copy();
            if let Err(err) = s.services.settings.set_keep_installers(keep) {
                tracing::warn!(err, "cannot save the choice of a copy on the NAS");
            }
        }));
        page.on_choose_program(indexed(this, ui, Self::choose_program));
        page.on_cancel(action(this, ui, |s, _| {
            if let Some(installer) = &s.services.installer {
                installer.cancel();
            }
        }));
        page.on_refresh(action(this, ui, Self::refresh));
        page.on_art_found(action(this, ui, Self::show_cover));
        let (state, weak) = (Rc::clone(this), ui.as_weak());
        page.on_open_sheet(move || {
            // Outside of any borrow: the sheet reads the library too.
            let row = state.borrow().added_row();
            if let (Some(ui), Some(row)) = (weak.upgrade(), row) {
                ui.global::<crate::generated::LibraryPage>()
                    .invoke_open(count(row));
            }
        });
    }

    /// Looks for what the chosen file (or folder) leads to.
    fn look(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let Some(installer) = &self.services.installer else {
            return;
        };
        self.found.clear();
        page.set_stage(0);
        page.set_problem(0);
        page.set_known(0);
        page.set_store("".into());
        page.set_instead_of("".into());
        page.set_runner_index(0);
        page.set_keep_copy(self.services.settings.keep_installers());
        let file = page.get_file();
        let mut selected = 0;
        if !file.trim().is_empty() {
            let chosen = PathBuf::from(file.trim());
            match installer.find(&chosen) {
                Ok(found) => {
                    if found.redirected {
                        page.set_instead_of(name(&chosen).as_str().into());
                    }
                    selected = found.selected;
                    self.found = found.packages;
                }
                Err(problem) => show_problem(&page, &problem),
            }
        }
        // The same file, as an installer or as the game: not two games.
        let has = |kind| self.found.iter().any(|p| p.kind == kind);
        page.set_either(has(DownloadKind::Setup) && has(DownloadKind::Program));
        let names = self.found.iter().map(|g| g.title.as_str().into());
        page.set_game_options(model(names.collect::<Vec<SharedString>>()));
        page.set_game_index(count(selected));
        self.show_package(ui, selected);
    }

    /// Fills the form with the game `index`.
    fn show_package(&mut self, ui: &DesktopWindow, index: usize) {
        let page = ui.global::<InstallPage>();
        let Some(game) = self.found.get(index).cloned() else {
            return;
        };
        page.set_kind(match game.kind {
            DownloadKind::Installers => 0,
            DownloadKind::Archive => 1,
            DownloadKind::Setup => 2,
            DownloadKind::Program => 3,
        });
        page.set_title_text(game.title.as_str().into());
        page.set_version(game.version.as_str().into());
        page.set_starts_with(name(&game.installer).as_str().into());
        let nas = self.services.backup.is_some() && self.services.settings.nas().enabled;
        page.set_nas(nas && !game.files.is_empty());
        let rows = game.addons.iter().map(|a| AddonRow {
            title: a.title.as_str().into(),
            ticked: true,
        });
        page.set_addons(model(rows.collect()));
        let windows = needs_runner(&game);
        page.set_windows(windows || game.kind == DownloadKind::Archive);
        let missing = windows && self.runners.is_empty();
        page.set_problem(i32::from(missing));
        page.set_can_start(!missing);
        page.set_keep_saves(true);
        page.set_confirm_erase(false);
        self.known = None;
        self.compare(ui);
        if let Some(known) = &self.known {
            // It may have been renamed.
            page.set_title_text(known.title.as_str().into());
        }
        let own = self.known.as_ref().and_then(twin::own_folder);
        let dir = own.filter(|_| game.kind != DownloadKind::Program);
        let dir = dir.as_ref().unwrap_or(&game.dir);
        page.set_dir(dir.to_string_lossy().as_ref().into());
    }

    fn selected(&self, page: &InstallPage) -> Option<&Package> {
        let index = usize::try_from(page.get_game_index()).ok()?;
        self.found.get(index)
    }

    /// Tells whether the game is already there, in lico or in a store.
    fn compare(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let Some(package) = self.selected(&page) else {
            return;
        };
        let library = self.library.borrow();
        let games = library.games();
        let typed = page.get_title_text();
        let known = [package.title.as_str(), typed.as_str()]
            .into_iter()
            .find_map(|title| {
                let new = Newcomer {
                    title,
                    dir: &package.dir,
                    file: &package.installer,
                };
                twin::known(games, &new)
            });
        let program = package.kind == DownloadKind::Program;
        let same_file = known.is_some_and(|g| {
            Path::new(&NativeGame::from_game(g).command) == package.installer.as_path()
        });
        page.set_known(match known {
            None => 0,
            Some(_) if !program => 1,
            Some(_) if same_file => 2,
            Some(_) => 3,
        });
        page.set_known_title(known.map_or("", |g| g.title.as_str()).into());
        // Its files are the user's: they stay.
        let left = known.filter(|g| !program && twin::own_folder(g).is_none());
        let left = left.and_then(|g| g.install_dir.as_deref());
        page.set_left_dir(
            left.unwrap_or(Path::new(""))
                .to_string_lossy()
                .as_ref()
                .into(),
        );
        let store = [package.title.as_str(), typed.as_str()]
            .into_iter()
            .find_map(|title| twin::in_store(games, title));
        page.set_store(store.map_or("", |g| g.source.as_str()).into());
        page.set_store_title(store.map_or("", |g| g.title.as_str()).into());
        let known = known.cloned();
        drop(library);
        self.known = known;
    }

    /// Opens a dialog for field 0 the file of the game, 1 where to install.
    fn browse(&self, ui: &DesktopWindow, field: i32) {
        let page = ui.global::<InstallPage>();
        let (current, title) = if field == 0 {
            (page.get_file(), page.get_pick_file())
        } else {
            (page.get_dir(), page.get_pick_folder())
        };
        // The game's folder does not exist yet: its parent does.
        let start = start_dir(&current).filter(|d| d.is_dir());
        let picker = &self.services.picker;
        pick_path(ui, picker, &title, field != 0, start, move |ui, answer| {
            let page = ui.global::<InstallPage>();
            let Ok(path) = answer else {
                page.set_problem(2);
                return;
            };
            if field == 0 {
                page.set_file(path.to_string_lossy().as_ref().into());
                page.invoke_look();
            } else {
                // The chosen folder gets one for the game, unless it is already named so.
                let title = PathBuf::from(page.get_dir().as_str());
                let name = title.file_name().map(PathBuf::from).unwrap_or_default();
                let dir = if path.file_name() == title.file_name() {
                    path
                } else {
                    path.join(name)
                };
                page.set_dir(dir.to_string_lossy().as_ref().into());
            }
        });
    }

    /// The build chosen, else the one the game already uses, else the best one.
    fn runner(&self, page: &InstallPage) -> DetectedRunner {
        let index = usize::try_from(page.get_runner_index()).unwrap_or(0);
        let chosen = index.checked_sub(1).and_then(|i| self.runners.get(i));
        let used = self.known.as_ref().and_then(|game| {
            let path = NativeGame::from_game(game).runner_path?;
            self.runners.iter().find(|r| r.path == Path::new(&path))
        });
        let best = chosen.or(used).or(self.runners.first()).cloned();
        // Not needed by a Linux game.
        best.unwrap_or_else(|| DetectedRunner {
            kind: RunnerKind::Wine,
            name: "Wine".into(),
            path: "wine".into(),
        })
    }

    fn install(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let Some(installer) = &self.services.installer else {
            return;
        };
        let Some(game) = self.selected(&page) else {
            return;
        };
        let typed = page.get_title_text();
        let title = match typed.trim() {
            "" => game.title.clone(),
            typed => typed.to_owned(),
        };
        let ticked = page.get_addons();
        let addons = game.addons.iter().zip(ticked.iter());
        page.set_problem(0);
        let request = InstallRequest {
            kind: game.kind,
            title,
            installer: game.installer.clone(),
            addons: addons
                .filter(|(_, row)| row.ticked)
                .map(|(addon, _)| addon.clone())
                .collect(),
            dir: PathBuf::from(page.get_dir().trim()),
            runner: self.runner(&page),
            replaces: self.known.as_ref().map(|known| Replaced {
                game: known.id.clone(),
                keep_saves: page.get_keep_saves(),
            }),
        };
        page.set_stage(1);
        installer.start(request);
        let save = page.get_nas() && page.get_keep_copy();
        self.new_game = None;
        self.added = None;
        page.set_programs(model(Vec::new()));
        page.set_cover(slint::Image::default());
        if save {
            self.back_up(ui, true);
        }
        self.refresh(ui);
    }

    /// Saves the chosen game on the NAS; `installing`: `judge` follows.
    fn back_up(&mut self, ui: &DesktopWindow, installing: bool) {
        let game = self.selected(&ui.global::<InstallPage>());
        if let (Some(backup), Some(game)) = (&self.services.backup, game) {
            backup.start(BackupRequest {
                title: game.title.clone(),
                kind: game.kind,
                files: game.files.clone(),
                on_trial: installing,
            });
            if installing {
                self.on_trial = game.files.first().cloned();
            }
        }
    }
}

/// Whether nothing can be done with `game` without Wine or Proton.
fn needs_runner(game: &Package) -> bool {
    let msi = game
        .installer
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("msi"));
    game.kind != DownloadKind::Archive && (msi || is_windows(&game.installer))
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}
