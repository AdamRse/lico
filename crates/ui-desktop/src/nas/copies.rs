//! Copies of library items (store-less games, ROM folders, profiles, BIOS) to/from the NAS:
//! item list, preview by dry run, confirmation, progress and result.

use lico_core::model::{Direction, LibraryItem};
use lico_core::services::{NasJob, RemoteError, TransferReport};
use slint::ComponentHandle;

use super::{NasSection, form, text};
use crate::bind::{count, model};
use crate::generated::{DesktopWindow, NasItemRow, NasPage};

impl NasSection {
    /// Asks for the list of items that can be copied.
    pub(super) fn refresh_items(&mut self, ui: &DesktopWindow) {
        ui.global::<NasPage>().set_items_status(1);
        self.send(NasJob::Items);
    }

    pub(super) fn show_items(&self, ui: &DesktopWindow) {
        let rows: Vec<NasItemRow> = self
            .items
            .iter()
            .map(|i| NasItemRow {
                kind: form::kind_code(i.kind),
                name: text(&i.name),
                place: form::place_code(i),
                local: i
                    .local
                    .as_deref()
                    .map(|p| text(&p.to_string_lossy()))
                    .unwrap_or_default(),
            })
            .collect();
        let page = ui.global::<NasPage>();
        page.set_items(model(rows));
        page.set_items_status(2);
    }

    /// Asks what copying item `index` would do (dry run).
    pub(super) fn preview(&mut self, ui: &DesktopWindow, index: usize, direction: Direction) {
        let Some(item) = self.items.get(index).cloned() else {
            return;
        };
        let page = ui.global::<NasPage>();
        page.set_copy_item(i32::try_from(index).unwrap_or(-1));
        page.set_copy_direction(i32::from(direction == Direction::Fetch));
        page.set_copy_stage(1);
        self.copy = Some((item.clone(), direction));
        self.send(NasJob::Transfer {
            item,
            direction,
            dry_run: true,
        });
    }

    pub(super) fn confirm_copy(&mut self, ui: &DesktopWindow) {
        let Some((item, direction)) = self.copy.clone() else {
            return;
        };
        let page = ui.global::<NasPage>();
        page.set_copy_progress(0.0);
        page.set_copy_stage(3);
        self.send(NasJob::Transfer {
            item,
            direction,
            dry_run: false,
        });
    }

    pub(super) fn cancel_copy(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<NasPage>();
        page.set_copy_stage(0);
        page.set_copy_item(-1);
    }

    /// Shows the answer to a dry run or the end of a copy.
    pub(super) fn transferred(
        &mut self,
        ui: &DesktopWindow,
        item: &LibraryItem,
        direction: Direction,
        dry_run: bool,
        result: Result<TransferReport, RemoteError>,
    ) {
        let page = ui.global::<NasPage>();
        // A late answer about another copy than the one shown is ignored.
        if self.copy.as_ref() != Some(&(item.clone(), direction)) {
            return;
        }
        match result {
            Ok(report) if dry_run => {
                if report.files == 0 {
                    page.set_copy_stage(6);
                } else {
                    page.set_copy_files(count(report.files));
                    page.set_copy_kb(count(report.bytes / 1024));
                    page.set_copy_stage(2);
                }
            }
            Ok(report) => {
                tracing::info!(
                    item = item.name,
                    ?direction,
                    files = report.files,
                    "NAS copy done"
                );
                page.set_copy_stage(4);
                if direction == Direction::Fetch {
                    // A fetched game or emulator profiles change the library.
                    self.library.borrow_mut().rescan(ui);
                }
                // Keep the confirmation line on this item after the list is read again.
                self.send(NasJob::Items);
            }
            Err(err) => {
                page.set_copy_problem(form::problem_code(err.problem));
                page.set_copy_detail(text(&err.detail));
                page.set_copy_stage(5);
            }
        }
    }
}
