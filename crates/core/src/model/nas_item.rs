//! Things copied to/from lico's folder on the NAS on demand (`LibraryItem`: a store-less game,
//! an archive to install, a ROM folder, an emulator, the emulator profiles, a BIOS folder), the
//! copy direction, how both copies compare, and what an installation gave (`InstalledGame`).

use std::path::PathBuf;

use super::{Comparison, GameId};

/// What kind of thing an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemKind {
    /// Files of a store-less game, as sent by lico.
    Game,
    /// A game in a zip, 7z or tar file: installed on this PC when fetched.
    Archive,
    /// GOG's installers of a game: fetched, they still have to be run.
    Installer,
    Roms,
    /// An emulator: an AppImage, or the folder of a portable one.
    App,
    Bios,
    Profiles,
}

/// Something that can be copied to/from the NAS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    pub kind: ItemKind,
    /// Game id, archive, console or emulator name, or empty for the profiles folder.
    pub key: String,
    /// Shown name (game title, platform, emulator).
    pub name: String,
    /// Where it is on this PC; `None` = not on this PC yet.
    pub local: Option<PathBuf>,
    /// Where to put it on this PC, when it is known before the copy.
    pub target: Option<PathBuf>,
    /// File or folder on the NAS.
    pub remote: PathBuf,
    /// The NAS already has it.
    pub on_nas: bool,
    /// Differences between both copies, when there are two.
    pub changes: Comparison,
    /// ROMs of a console no emulator profile plays.
    pub no_emulator: bool,
}

/// Where the newest files of an item are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Both copies are the same.
    Both,
    OnlyPc,
    OnlyNas,
    /// Some files are newer on the NAS, none on this PC.
    NasNewer,
    PcNewer,
    /// No file is newer, but the NAS has more of them.
    NasMore,
    PcMore,
    /// Each side has something the other lacks.
    Mixed,
}

impl LibraryItem {
    /// Where the newest files are.
    pub fn place(&self) -> Place {
        let c = &self.changes;
        match (self.local.is_some(), self.on_nas) {
            (true, false) => return Place::OnlyPc,
            (false, _) => return Place::OnlyNas,
            (true, true) => {}
        }
        match (c.nas_newer + c.nas_only > 0, c.pc_newer + c.pc_only > 0) {
            (false, false) => Place::Both,
            (true, true) => Place::Mixed,
            (true, false) if c.nas_newer > 0 => Place::NasNewer,
            (true, false) => Place::NasMore,
            (false, true) if c.pc_newer > 0 => Place::PcNewer,
            (false, true) => Place::PcMore,
        }
    }

    /// Whether this PC's copy can be sent: files installed from the NAS are not its archive.
    pub fn can_send(&self) -> bool {
        self.local.is_some()
            && !matches!(
                self.kind,
                ItemKind::Archive | ItemKind::App | ItemKind::Installer
            )
    }
}

/// Copy direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// This PC → NAS.
    Send,
    /// NAS → this PC.
    Fetch,
}

/// A game just installed from an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledGame {
    pub game: GameId,
    /// Programs found in its files, the likeliest first.
    pub programs: Vec<PathBuf>,
    /// The one that starts the game (index in `programs`).
    pub chosen: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_follows_the_differences() {
        let mut item = LibraryItem {
            kind: ItemKind::Roms,
            key: "snes".into(),
            name: "Super Nintendo".into(),
            local: Some("/roms".into()),
            target: None,
            remote: "lico/roms/snes".into(),
            on_nas: true,
            changes: Comparison::default(),
            no_emulator: false,
        };
        let place = |nas_newer, nas_only, pc_newer, pc_only| {
            let mut item = item.clone();
            item.changes = Comparison {
                nas_newer,
                nas_only,
                pc_newer,
                pc_only,
            };
            item.place()
        };
        assert_eq!(place(0, 0, 0, 0), Place::Both);
        assert_eq!(place(1, 2, 0, 0), Place::NasNewer);
        assert_eq!(place(0, 2, 0, 0), Place::NasMore);
        assert_eq!(place(0, 0, 1, 0), Place::PcNewer);
        assert_eq!(place(0, 0, 0, 3), Place::PcMore);
        assert_eq!(place(1, 0, 0, 3), Place::Mixed);
        assert!(item.can_send());
        item.on_nas = false;
        assert_eq!(item.place(), Place::OnlyPc);
        item.local = None;
        assert_eq!(item.place(), Place::OnlyNas);
    }
}
