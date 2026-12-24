//! "Add a game" panel, once started: the progress, the problems and the result (`refresh`, called
//! when the installer says something), and what the backup on the NAS learns from it (`judge`).

use lico_core::model::GameId;
use lico_core::services::{InstallProblem, InstallState, InstallWork, Verdict};
use slint::{ComponentHandle, Image};

use super::{InstallPanel, program};
use crate::bind::{count, model};
use crate::generated::{DesktopWindow, InstallPage};

impl InstallPanel {
    /// The installation ended: tells the backup what it showed of the files.
    fn judge(&mut self, verdict: Verdict) {
        if let (Some(backup), Some(file)) = (&self.services.backup, self.on_trial.take()) {
            backup.judge(&file, verdict);
        }
    }

    /// The user says which program starts the game just installed.
    pub(super) fn choose_program(&mut self, ui: &DesktopWindow, index: usize) {
        let Some(new) = &self.new_game else { return };
        let runner = self.runners.first();
        match program::choose(self.services.games.as_ref(), new, index, runner) {
            Ok(()) => self.library.borrow_mut().reload(ui),
            Err(err) => tracing::error!(%err, "cannot change the program of the game"),
        }
    }

    /// Row of the game just added in the list.
    pub(super) fn added_row(&self) -> Option<usize> {
        self.library.borrow().row_of(self.added.as_ref()?)
    }

    /// Shows the cover of the game just added, once found.
    pub(super) fn show_cover(&mut self, ui: &DesktopWindow) {
        let Some(id) = &self.added else { return };
        let Ok(Some(game)) = self.services.games.game(id) else {
            return;
        };
        let cover = (self.services.art)(&game).cover;
        if let Some(cover) = cover.and_then(|file| Image::load_from_path(&file).ok()) {
            ui.global::<InstallPage>().set_cover(cover);
        }
    }

    /// Shows where the installation is.
    pub(super) fn refresh(&mut self, ui: &DesktopWindow) {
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
                work,
            } => {
                page.set_work(match work {
                    InstallWork::Installing => 0,
                    InstallWork::Unpacking => 1,
                    InstallWork::InWindow => 2,
                });
                page.set_step_title(title.as_str().into());
                page.set_step(count(step));
                page.set_steps(count(steps));
                page.set_percent(percent.into());
                page.set_stage(1);
            }
            InstallState::Done {
                game,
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
                    self.ended(ui, game);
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

    fn ended(&mut self, ui: &DesktopWindow, game: GameId) {
        self.added = Some(game);
        self.library.borrow_mut().added(ui);
        self.show_cover(ui);
    }
}

/// Codes of `InstallTexts.problem`.
pub(super) fn show_problem(page: &InstallPage, problem: &InstallProblem) {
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
        InstallProblem::NothingInstalled => (20, String::new()),
        InstallProblem::UnknownFile(file) => (21, file.clone()),
        InstallProblem::BadArchive(detail) => (22, detail.clone()),
        InstallProblem::NoUnpacker(detail) => (23, detail.clone()),
    };
    page.set_problem_detail(detail.as_str().into());
    page.set_problem(code);
}
