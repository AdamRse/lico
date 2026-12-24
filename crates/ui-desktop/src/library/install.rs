//! "Install a GOG game" panel (Library section): the folder of downloads, what lico found in it
//! (`GameInstall::find`), the choices of the user, then the progress and the result. Must not know
//! how games are installed.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::{DetectedRunner, RunnerKind};
use lico_core::services::{GameInstall, InstallProblem, InstallRequest, InstallState, Package};
use slint::{ComponentHandle, Model, SharedString};

use super::Library;
use crate::bind::{action, count, indexed, model, with_arg};
use crate::generated::{AddonRow, DesktopWindow, InstallPage};
use crate::picker::{FilePicker, pick_path, start_dir};

/// Panel state kept on the UI thread.
pub struct InstallPanel {
    installer: Option<Arc<dyn GameInstall>>,
    picker: Arc<dyn FilePicker>,
    library: Rc<RefCell<Library>>,
    /// Builds that run Windows games: Proton first, Wine last.
    runners: Vec<DetectedRunner>,
    found: Vec<Package>,
}

impl InstallPanel {
    pub fn new(
        installer: Option<Arc<dyn GameInstall>>,
        picker: Arc<dyn FilePicker>,
        library: Rc<RefCell<Library>>,
        runners: &[DetectedRunner],
    ) -> Self {
        let mut runners = runners.to_vec();
        runners.retain(|r| r.kind != RunnerKind::Native);
        runners.sort_by_key(|r| r.kind != RunnerKind::Proton);
        Self {
            installer,
            picker,
            library,
            runners,
            found: Vec::new(),
        }
    }

    /// Connects the panel's callbacks.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        {
            let state = this.borrow();
            page.set_available(state.installer.is_some());
            let names = state.runners.iter().map(|r| r.name.as_str().into());
            page.set_runner_options(model(names.collect::<Vec<SharedString>>()));
            if let Some(installer) = &state.installer {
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
        page.on_cancel(action(this, ui, |s, _| {
            if let Some(installer) = &s.installer {
                installer.cancel();
            }
        }));
        page.on_refresh(action(this, ui, Self::refresh));
    }

    /// Looks for games in the typed folder.
    fn look(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let Some(installer) = &self.installer else {
            return;
        };
        self.found.clear();
        page.set_stage(0);
        page.set_problem(0);
        let folder = page.get_folder();
        if !folder.trim().is_empty() {
            match installer.find(&PathBuf::from(folder.trim())) {
                Ok(found) => self.found = found,
                Err(problem) => show_problem(&page, &problem),
            }
        }
        let names = self.found.iter().map(|g| g.title.as_str().into());
        page.set_game_options(model(names.collect::<Vec<SharedString>>()));
        page.set_game_index(0);
        self.show_package(ui, 0);
    }

    /// Fills the form with the game `index`.
    fn show_package(&mut self, ui: &DesktopWindow, index: usize) {
        let page = ui.global::<InstallPage>();
        let Some(game) = self.found.get(index) else {
            return;
        };
        page.set_title_text(game.title.as_str().into());
        page.set_dir(game.dir.to_string_lossy().as_ref().into());
        let rows = game.addons.iter().map(|a| AddonRow {
            title: a.title.as_str().into(),
            ticked: true,
        });
        page.set_addons(model(rows.collect()));
        if self.runners.is_empty() {
            page.set_problem(1);
        }
    }

    /// Opens a dialog for field 0 the folder of downloads, 1 where to install.
    fn browse(&self, ui: &DesktopWindow, field: i32) {
        let page = ui.global::<InstallPage>();
        let current = if field == 0 {
            page.get_folder()
        } else {
            page.get_dir()
        };
        // The game's folder does not exist yet: its parent does.
        let start = start_dir(&current).filter(|d| d.is_dir());
        pick_path(
            ui,
            &self.picker,
            &page.get_pick_folder(),
            true,
            start,
            move |ui, answer| {
                let page = ui.global::<InstallPage>();
                let Ok(path) = answer else {
                    page.set_problem(2);
                    return;
                };
                if field == 0 {
                    page.set_folder(path.to_string_lossy().as_ref().into());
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
        let Some(installer) = &self.installer else {
            return;
        };
        let Some(game) = self.found.get(index(page.get_game_index())) else {
            return;
        };
        let Some(runner) = self.runners.get(index(page.get_runner_index())) else {
            page.set_problem(1);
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
        installer.start(InstallRequest {
            title,
            installer: game.installer.clone(),
            addons: addons
                .filter(|(_, row)| row.ticked)
                .map(|(addon, _)| addon.clone())
                .collect(),
            dir: PathBuf::from(page.get_dir().trim()),
            runner: runner.clone(),
        });
        page.set_stage(1);
        self.refresh(ui);
    }

    /// Shows where the installation is.
    fn refresh(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<InstallPage>();
        let Some(installer) = &self.installer else {
            return;
        };
        match installer.state() {
            InstallState::Idle => {}
            InstallState::Running {
                title,
                step,
                steps,
                percent,
            } => {
                page.set_step_title(title.as_str().into());
                page.set_step(count(step));
                page.set_steps(count(steps));
                page.set_percent(percent.into());
                page.set_stage(1);
            }
            InstallState::Done { title, failed } => {
                // Told once: the answer to an earlier notification may already show it.
                if page.get_stage() == 1 {
                    page.set_step_title(title.as_str().into());
                    page.set_failed_addons(failed.join(", ").as_str().into());
                    page.set_stage(2);
                    self.library.borrow_mut().added(ui);
                }
            }
            InstallState::Failed(problem) => {
                page.set_stage(0);
                show_problem(&page, &problem);
            }
            InstallState::Cancelled => {
                page.set_stage(0);
                page.set_problem(3);
            }
        }
    }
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
    };
    page.set_problem_detail(detail.as_str().into());
    page.set_problem(code);
}
