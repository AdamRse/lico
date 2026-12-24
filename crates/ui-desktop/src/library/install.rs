//! "Install a game" panel (Library section): the file chosen by the user, what lico found from it
//! (`GameInstall::find`), the choices of the user, then the progress and the result. Also asks
//! for the copy kept on the NAS, which then goes on by itself (`backup`). Must not know how
//! games are installed.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::{DetectedRunner, InstalledGame, RunnerKind};
use lico_core::services::{
    BackupRequest, DownloadKind, GameBackup, GameInstall, GameRepository, InstallProblem,
    InstallRequest, InstallState, Package, Verdict,
};
use slint::{ComponentHandle, Model, SharedString};

use super::{Library, program};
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
}

/// Panel state kept on the UI thread.
pub struct InstallPanel {
    services: InstallServices,
    library: Rc<RefCell<Library>>,
    /// Builds that run Windows games: Proton first, Wine last.
    runners: Vec<DetectedRunner>,
    found: Vec<Package>,
    /// The program chosen, when it is not an installer.
    program: Option<PathBuf>,
    /// Programs of the game just installed from an archive.
    new_game: Option<InstalledGame>,
    /// First file of the game being installed and saved at the same time.
    on_trial: Option<PathBuf>,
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
            program: None,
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
            let names = state.runners.iter().map(|r| r.name.as_str().into());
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
        page.on_look(action(this, ui, Self::look));
        page.on_game_changed(indexed(this, ui, Self::show_package));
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
        page.on_add_program(action(this, ui, Self::add_program));
        page.on_choose_program(indexed(this, ui, Self::choose_program));
        page.on_cancel(action(this, ui, |s, _| {
            if let Some(installer) = &s.services.installer {
                installer.cancel();
            }
        }));
        page.on_refresh(action(this, ui, Self::refresh));
    }

    /// Looks for what the chosen file (or folder) leads to.
    fn look(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let Some(installer) = &self.services.installer else {
            return;
        };
        self.found.clear();
        self.program = None;
        page.set_stage(0);
        page.set_problem(0);
        page.set_instead_of("".into());
        let nas = self.services.backup.is_some() && self.services.settings.nas().enabled;
        page.set_nas(nas);
        page.set_keep_copy(nas && self.services.settings.keep_installers());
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
                Err(problem) => {
                    show_problem(&page, &problem);
                    if let InstallProblem::NotInstaller(program) = problem {
                        self.program = Some(program);
                    }
                }
            }
        }
        let names = self.found.iter().map(|g| g.title.as_str().into());
        page.set_game_options(model(names.collect::<Vec<SharedString>>()));
        page.set_game_index(count(selected));
        self.show_package(ui, selected);
    }

    /// Fills the form with the game `index`.
    fn show_package(&mut self, ui: &DesktopWindow, index: usize) {
        let page = ui.global::<InstallPage>();
        let Some(game) = self.found.get(index) else {
            return;
        };
        page.set_title_text(game.title.as_str().into());
        page.set_version(game.version.as_str().into());
        page.set_starts_with(name(&game.installer).as_str().into());
        page.set_archive(game.kind == DownloadKind::Archive);
        page.set_dir(game.dir.to_string_lossy().as_ref().into());
        let rows = game.addons.iter().map(|a| AddonRow {
            title: a.title.as_str().into(),
            ticked: true,
        });
        page.set_addons(model(rows.collect()));
        if self.runners.is_empty() && game.kind == DownloadKind::Installers {
            page.set_problem(1);
        }
    }

    /// Opens a dialog for field 0 the downloaded file, 1 where to install.
    fn browse(&self, ui: &DesktopWindow, field: i32) {
        let page = ui.global::<InstallPage>();
        let current = if field == 0 {
            page.get_file()
        } else {
            page.get_dir()
        };
        let title = if field == 0 {
            page.get_pick_file()
        } else {
            page.get_pick_folder()
        };
        // The game's folder does not exist yet: its parent does.
        let start = start_dir(&current).filter(|d| d.is_dir());
        pick_path(
            ui,
            &self.services.picker,
            &title,
            field != 0,
            start,
            move |ui, answer| {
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
            },
        );
    }

    fn install(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let index = |i: i32| usize::try_from(i).unwrap_or(0);
        let Some(installer) = &self.services.installer else {
            return;
        };
        let Some(game) = self.found.get(index(page.get_game_index())) else {
            return;
        };
        let chosen = self.runners.get(index(page.get_runner_index())).cloned();
        let runner = match game.kind {
            // May be a Linux game.
            DownloadKind::Archive => chosen.unwrap_or_else(|| DetectedRunner {
                kind: RunnerKind::Wine,
                name: "Wine".into(),
                path: "wine".into(),
            }),
            DownloadKind::Installers => {
                let Some(runner) = chosen else {
                    page.set_problem(1);
                    return;
                };
                runner
            }
        };
        let typed = page.get_title_text();
        let title = match typed.trim() {
            "" => game.title.clone(),
            typed => typed.to_owned(),
        };
        let ticked = page.get_addons();
        let addons = game.addons.iter().zip(ticked.iter());
        page.set_problem(0);
        installer.start(InstallRequest {
            kind: game.kind,
            title,
            installer: game.installer.clone(),
            addons: addons
                .filter(|(_, row)| row.ticked)
                .map(|(addon, _)| addon.clone())
                .collect(),
            dir: PathBuf::from(page.get_dir().trim()),
            runner,
        });
        self.new_game = None;
        page.set_programs(model(Vec::new()));
        page.set_stage(1);
        if page.get_keep_copy() {
            self.back_up(ui, true);
        }
        self.refresh(ui);
    }

    /// Saves the chosen game on the NAS; `installing`: `judge` follows.
    fn back_up(&mut self, ui: &DesktopWindow, installing: bool) {
        let index = ui.global::<InstallPage>().get_game_index();
        let game = usize::try_from(index).ok().and_then(|i| self.found.get(i));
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

    /// The installation ended: tells the backup what it showed of the files.
    fn judge(&mut self, verdict: Verdict) {
        if let (Some(backup), Some(file)) = (&self.services.backup, self.on_trial.take()) {
            backup.judge(&file, verdict);
        }
    }

    /// The chosen program is a game already installed: goes on in the editor.
    fn add_program(&mut self, ui: &DesktopWindow) {
        if let Some(program) = self.program.take() {
            let page = ui.global::<InstallPage>();
            page.set_open(false);
            page.set_problem(0);
            page.set_file("".into());
            self.library.borrow_mut().add_program(ui, &program);
        }
    }

    /// The user says which program starts the game just installed.
    fn choose_program(&mut self, ui: &DesktopWindow, index: usize) {
        let Some(new) = &self.new_game else { return };
        let runner = self.runners.first();
        match program::choose(self.services.games.as_ref(), new, index, runner) {
            Ok(()) => self.library.borrow_mut().reload(ui),
            Err(err) => tracing::error!(%err, "cannot change the program of the game"),
        }
    }

    /// Shows where the installation is.
    fn refresh(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let Some(installer) = &self.services.installer else {
            return;
        };
        match installer.state() {
            InstallState::Idle => {}
            InstallState::Running {
                title,
                step,
                steps,
                percent,
                unpacking,
            } => {
                page.set_unpacking(unpacking);
                page.set_step_title(title.as_str().into());
                page.set_step(count(step));
                page.set_steps(count(steps));
                page.set_percent(percent.into());
                page.set_stage(1);
            }
            InstallState::Done {
                title,
                failed,
                programs,
            } => {
                self.judge(if failed.is_empty() {
                    Verdict::Good
                } else {
                    Verdict::Unknown
                });
                // Told once: the answer to an earlier notification may already show it.
                if page.get_stage() == 1 {
                    page.set_step_title(title.as_str().into());
                    page.set_failed_addons(failed.join(", ").as_str().into());
                    if let Some(new) = programs {
                        let names = new.programs.iter().map(|p| p.to_string_lossy());
                        let names = names.map(|n| n.as_ref().into()).collect();
                        page.set_programs(model(names));
                        page.set_program(count(new.chosen));
                        self.new_game = Some(new);
                    }
                    page.set_stage(2);
                    self.library.borrow_mut().added(ui);
                }
            }
            InstallState::Failed(problem) => {
                let bad_files = matches!(
                    problem,
                    InstallProblem::MissingPart(_)
                        | InstallProblem::BrokenPart(_)
                        | InstallProblem::BadArchive(_)
                );
                // Half a game is not worth saving.
                self.judge(if bad_files {
                    Verdict::Bad
                } else {
                    Verdict::Unknown
                });
                page.set_stage(0);
                show_problem(&page, &problem);
            }
            InstallState::Cancelled => {
                self.judge(Verdict::Unknown);
                page.set_stage(0);
                page.set_problem(3);
            }
        }
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Codes of `InstallTexts.problem`.
fn show_problem(page: &InstallPage, problem: &InstallProblem) {
    let gigabytes = |bytes: u64| format!("{:.1}", bytes as f64 / 1e9);
    let (code, detail) = match problem {
        InstallProblem::NoInstaller => (10, String::new()),
        InstallProblem::Unreadable(detail) => (11, detail.clone()),
        InstallProblem::MissingPart(file) => (12, file.clone()),
        InstallProblem::BrokenPart(file) => (13, file.clone()),
        InstallProblem::FolderInUse => (14, String::new()),
        InstallProblem::BadFolder(detail) => (15, detail.clone()),
        InstallProblem::NoSpace(need, free) => {
            page.set_problem_free(gigabytes(*free).as_str().into());
            (16, gigabytes(*need))
        }
        InstallProblem::AddonOnly => (17, String::new()),
        InstallProblem::NoExecutable(dir) => (18, dir.to_string_lossy().into_owned()),
        InstallProblem::Failed(detail) => (19, detail.clone()),
        InstallProblem::NotInstaller(program) => (20, name(program)),
        InstallProblem::UnknownFile(file) => (21, file.clone()),
        InstallProblem::BadArchive(detail) => (22, detail.clone()),
        InstallProblem::NoUnpacker(detail) => (23, detail.clone()),
    };
    page.set_problem_detail(detail.as_str().into());
    page.set_problem(code);
}
