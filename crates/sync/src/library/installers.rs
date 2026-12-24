//! GOG's installers saved on the NAS (`installers/<game>/`, see `backup`): listed with the title
//! and version their names give. Fetching one only copies its files here; installing them is
//! the installer's work.

use std::path::Path;

use lico_core::model::release::ReleaseName;
use lico_core::model::{FileStamp, ItemKind, LibraryItem};
use lico_core::services::RemoteResult;

use super::items::by_folder;
use super::{INSTALLERS, LibrarySync};

/// Title and version of the game whose files are `files`: its name is the shortest.
fn title(files: &[FileStamp]) -> Option<String> {
    let game = files
        .iter()
        .filter_map(|f| ReleaseName::of_installer(f.path.to_str()?))
        .min_by_key(|n| n.words.len())?;
    Some(match &game.version {
        Some(version) => format!("{} {version}", game.title()),
        None => game.title(),
    })
}

impl LibrarySync {
    pub(super) fn installer_items(&self) -> RemoteResult<Vec<LibraryItem>> {
        let folders = by_folder(self.remote.tree(&self.root.join(INSTALLERS))?);
        let mut items = Vec::new();
        for (name, there) in folders {
            // Not one of lico's.
            let Some(title) = title(&there) else { continue };
            let here = self.games_dir.join(INSTALLERS).join(&name);
            let remote = Path::new(INSTALLERS).join(&name);
            let key = (name.as_str(), title.as_str());
            items.extend(self.folder_item(ItemKind::Installer, key, Some(here), remote, &there)?);
        }
        Ok(items)
    }
}
