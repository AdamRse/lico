//! "Copy on the NAS" panel (Library section): how the backup of a downloaded game goes, next to
//! its installation but independent from it, and the question asked when both copies conflict.
//! Must not decide anything: the backup does.

use std::sync::Arc;

use lico_core::model::ConflictReason;
use lico_core::services::{BackupResult, BackupState, GameBackup};
use slint::ComponentHandle;

use crate::generated::{BackupPage, DesktopWindow};
use crate::nas::problem_code;

/// Binds the panel; it keeps no state of its own.
pub struct BackupPanel;

impl BackupPanel {
    pub fn connect(ui: &DesktopWindow, backup: Option<Arc<dyn GameBackup>>) {
        let Some(backup) = backup else { return };
        let page = ui.global::<BackupPage>();
        let weak = ui.as_weak();
        backup.listen(Box::new(move || {
            // Fails only when the window is closing.
            let _ = weak.upgrade_in_event_loop(|ui| ui.global::<BackupPage>().invoke_refresh());
        }));
        let (b, weak) = (Arc::clone(&backup), ui.as_weak());
        page.on_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                show(&ui.global::<BackupPage>(), &b.state());
            }
        });
        let b = Arc::clone(&backup);
        page.on_answer(move |replace| b.answer(replace));
        page.on_cancel(move || backup.cancel());
    }
}

/// Codes of `BackupPage.stage`, `reason`.
fn show(page: &BackupPage, state: &BackupState) {
    let (stage, title) = match state {
        BackupState::Idle => (0, ""),
        BackupState::Looking { title } => (1, title.as_str()),
        BackupState::Sending {
            title,
            percent,
            stopping,
        } => {
            page.set_percent((*percent).into());
            page.set_stopping(*stopping);
            (2, title.as_str())
        }
        BackupState::Asking { title, conflict } => {
            let (reason, detail) = match &conflict.reason {
                ConflictReason::OtherContent(file) => (1, file.clone()),
                ConflictReason::UnknownOrder => (2, String::new()),
                ConflictReason::AddonsOnlyOnNas(addons) => (3, addons.join(", ")),
                ConflictReason::AddonsOnlyHere(addons) => (4, addons.join(", ")),
            };
            page.set_reason(reason);
            page.set_detail(detail.as_str().into());
            page.set_pc_version(conflict.pc.as_str().into());
            page.set_nas_version(conflict.nas.as_str().into());
            (3, title.as_str())
        }
        BackupState::Done { title, result } => {
            let stage = match result {
                BackupResult::Sent => 4,
                BackupResult::AlreadyThere => 5,
                BackupResult::NasNewer(version) => {
                    page.set_nas_version(version.as_str().into());
                    6
                }
                BackupResult::Kept => 7,
            };
            (stage, title.as_str())
        }
        BackupState::Waiting { title } => (10, title.as_str()),
        BackupState::Rejected { title } => (11, title.as_str()),
        BackupState::Cancelled { title } => (8, title.as_str()),
        BackupState::Failed { title, error } => {
            page.set_problem(problem_code(error.problem));
            page.set_detail(error.detail.as_str().into());
            (9, title.as_str())
        }
    };
    page.set_title(title.into());
    page.set_stage(stage);
}
