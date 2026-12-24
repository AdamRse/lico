//! Copies of library items (store-less games, ROM folders, profiles, BIOS) to/from the NAS:
//! item list, preview by dry run, confirmation, progress and result, and which program starts a
//! game installed from an archive.

use std::path::PathBuf;

use lico_core::model::native::attr;
use lico_core::model::programs::start_with;
use lico_core::model::{Direction, InstalledGame, LibraryItem};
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
            .map(|i| (i, form::place_code(i)))
            .map(|(i, (place, changes))| NasItemRow {
                kind: form::kind_code(i.kind),
                name: text(&i.name),
                place,
                changes: count(changes),
                can_send: i.can_send(),
                no_emulator: i.no_emulator,
                local: i
                    .local
                    .as_deref()
                    .map(|p| text(&p.to_string_lossy()))
                    .unwrap_or_default(),
            })
            .collect();
        let page = ui.global::<NasPage>();
        page.set_items(model(rows));
        // The list may have changed: the messages of a copy stay under its item.
        if let Some((copied, _)) = &self.copy
            && page.get_copy_stage() != 0
        {
            let row = self.items.iter().position(|i| i.remote == copied.remote);
            page.set_copy_item(row.map_or(-1, count));
        }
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
        page.set_programs(model(Vec::new()));
        self.new_game = None;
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
        installed: Option<InstalledGame>,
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
                if let Some(installed) = installed {
                    let names = installed.programs.iter();
                    let names = names.map(|p| text(&p.to_string_lossy())).collect();
                    page.set_programs(model(names));
                    page.set_program(count(installed.chosen));
                    self.new_game = Some(installed);
                }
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

    /// The user says which program starts the game just installed.
    pub(super) fn choose_program(&mut self, ui: &DesktopWindow, index: usize) {
        let Some(new) = &self.new_game else { return };
        let Some(program) = new.programs.get(index) else {
            return;
        };
        let games = &self.services.games;
        let changed = games.game(&new.game).and_then(|game| {
            let Some(mut game) = game else { return Ok(()) };
            let Some(folder) = game.attribute(attr::NAS_FOLDER).map(PathBuf::from) else {
                return Ok(());
            };
            start_with(&mut game, &folder, program, self.services.runner.as_ref());
            games.upsert_game(&game)
        });
        match changed {
            Ok(()) => self.library.borrow_mut().reload(ui),
            Err(err) => tracing::error!(%err, "cannot change the program of the game"),
        }
    }
}
