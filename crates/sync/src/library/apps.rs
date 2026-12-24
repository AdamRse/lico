//! Emulators of the NAS (`emulators/apps/`): an AppImage, or the folder of a portable one. They
//! are copied to lico's own folder, made startable, then given to the profiles that need them.

use std::path::{Path, PathBuf};

use lico_core::model::{Age, Comparison, EmulatorProfile, ItemKind, LibraryItem, age};
use lico_core::services::{
    RemoteEntry, RemoteResult, TransferOptions, TransferProgress, TransferReport,
};

use super::{APPS, LibrarySync, local_err, name_of, programs};
use crate::local::stamps;

fn is_app_image(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".appimage")
}

/// The program of an emulator copied to `path` (an AppImage or a folder).
fn program_of(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_owned());
    }
    let found = programs::find(path, &name_of(path)).ok()?;
    let linux = |p: &&PathBuf| !lico_core::model::programs::is_windows(p);
    found.iter().find(linux).map(|p| path.join(p))
}

/// The program of `profile`'s emulator among those copied from the NAS to `apps_dir` (the most
/// recent one).
pub fn app_program(apps_dir: &Path, profile: &EmulatorProfile) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(apps_dir)
        .ok()?
        .flatten()
        .filter(|e| profile.is_app(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    found.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    found.iter().find_map(|p| program_of(p))
}

impl LibrarySync {
    /// The item of an entry of `emulators/apps`; `None` when it is something else.
    pub(super) fn app_item(&self, entry: &RemoteEntry) -> RemoteResult<Option<LibraryItem>> {
        if !entry.is_dir && !is_app_image(&entry.name) {
            return Ok(None);
        }
        let local = self.apps_dir.join(&entry.name);
        let remote = self.root.join(APPS).join(&entry.name);
        let mut changes = Comparison::default();
        let mut here = false;
        if entry.is_dir {
            let files = stamps(&local).map_err(|e| local_err(&local, e))?;
            here = !files.is_empty();
            if here {
                changes = Comparison::of(&files, &self.remote.tree(&remote)?);
            }
            // Written there by the emulator itself (settings, caches): not a difference.
            changes.pc_only = 0;
            changes.pc_newer = 0;
        } else if let Ok(meta) = std::fs::metadata(&local) {
            here = true;
            let date = meta.modified().map_err(|e| local_err(&local, e))?;
            let nas = (entry.size, entry.modified);
            if age(nas, (meta.len(), date)) == Age::Newer {
                changes.nas_newer = 1;
            }
        }
        let name = match entry.name.len().checked_sub(".appimage".len()) {
            Some(end) if !entry.is_dir => &entry.name[..end],
            _ => &entry.name,
        };
        Ok(Some(LibraryItem {
            kind: ItemKind::App,
            key: entry.name.clone(),
            name: name.to_owned(),
            local: here.then(|| local.clone()),
            target: Some(local),
            remote,
            on_nas: true,
            changes,
            no_emulator: false,
        }))
    }

    /// Copies an emulator to this PC and gives it to the profiles needing it.
    pub(super) fn fetch_app(
        &self,
        item: &LibraryItem,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        let name = name_of(&item.remote);
        let target = self.apps_dir.join(&name);
        let report = if is_app_image(&name) {
            self.fetch_one(item, &target, options, progress)?
        } else {
            self.remote.pull(&item.remote, &target, options, progress)?
        };
        if options.dry_run {
            return Ok(report);
        }
        let Some(program) = program_of(&target) else {
            return Err(super::RemoteError::new(
                super::RemoteProblem::NoProgram,
                target.display().to_string(),
            ));
        };
        programs::allow_run(&program).map_err(|e| local_err(&program, e))?;
        self.give_to_profiles(&name, &program)?;
        Ok(report)
    }

    /// Copies the single file of `item` to `target` when it is another one.
    pub(super) fn fetch_one(
        &self,
        item: &LibraryItem,
        target: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        if item.local.is_some() && item.changes.same() {
            return Ok(TransferReport::default());
        }
        let folder = item.remote.parent().unwrap_or(Path::new(""));
        let name = name_of(&item.remote);
        let entries = self.remote.list(folder)?;
        let bytes = entries
            .iter()
            .find(|e| e.name == name)
            .map_or(0, |e| e.size);
        if !options.dry_run {
            if let Some(dir) = target.parent() {
                std::fs::create_dir_all(dir).map_err(|e| local_err(dir, e))?;
            }
            self.remote.pull_file(&item.remote, target, progress)?;
        }
        Ok(TransferReport { files: 1, bytes })
    }

    /// Profiles of this emulator now start `program`: those whose emulator is not installed,
    /// and those already using one of the NAS. One installed otherwise is left alone.
    fn give_to_profiles(&self, name: &str, program: &Path) -> RemoteResult<()> {
        let err = |e| local_err(&self.profiles_dir, e);
        for mut profile in self.profiles.load().map_err(err)?.profiles {
            let ours = self
                .expand(&profile.command.program)
                .starts_with(&self.apps_dir);
            if !profile.is_app(name) || !(ours || !(self.installed)(&profile)) {
                continue;
            }
            profile.command.program = program.to_string_lossy().into_owned();
            profile.command.flatpak = None;
            self.profiles.save(&profile).map_err(err)?;
            tracing::info!(profile = profile.id, program = %program.display(), "emulator of the NAS used");
        }
        Ok(())
    }
}
