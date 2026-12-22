//! Things of the library copied to/from the NAS's shared folder on demand (`LibraryItem`: a
//! store-less game, a ROM folder, the emulator profiles, a BIOS folder) and the copy direction.

use std::path::PathBuf;

/// What kind of thing an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemKind {
    Game,
    Roms,
    Profiles,
    Bios,
}

/// Something that can be copied to/from the NAS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    pub kind: ItemKind,
    /// Game id, profile id, platform key, or empty for the profiles folder.
    pub key: String,
    /// Shown name (game title, platform, emulator).
    pub name: String,
    /// Folder on this PC; `None` = a NAS game not on this PC yet.
    pub local: Option<PathBuf>,
    /// Folder on the NAS.
    pub remote: PathBuf,
    /// The NAS already has this folder.
    pub on_nas: bool,
}

/// Copy direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// This PC → NAS.
    Send,
    /// NAS → this PC.
    Fetch,
}
