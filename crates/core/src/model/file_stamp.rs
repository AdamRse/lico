//! `FileStamp`: a file seen from its folder (relative path, size, modification time), and the
//! comparison of two copies of a folder by these (`Comparison`): what is newer or missing on
//! each side. Copies keep the modification time, so equal stamps mean the same file. No I/O.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Dates closer than this are the same: protocols give whole seconds, some disks even ones.
const TOLERANCE: Duration = Duration::from_secs(2);

/// One file of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    /// Path inside the folder.
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

/// How a file here compares with its copy elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Same,
    /// The first one is newer (or as old, with another content).
    Newer,
    Older,
}

/// Compares two versions of a file, each as (size, modification time).
pub fn age(a: (u64, SystemTime), b: (u64, SystemTime)) -> Age {
    let apart =
        a.1.duration_since(b.1)
            .unwrap_or_else(|before| before.duration());
    if apart < TOLERANCE {
        if a.0 == b.0 { Age::Same } else { Age::Newer }
    } else if a.1 > b.1 {
        Age::Newer
    } else {
        Age::Older
    }
}

/// Differences between a folder of this PC and its copy on the NAS, in files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Comparison {
    /// On both sides, newer on the NAS.
    pub nas_newer: usize,
    /// Only on the NAS.
    pub nas_only: usize,
    /// On both sides, newer on this PC.
    pub pc_newer: usize,
    /// Only on this PC.
    pub pc_only: usize,
}

impl Comparison {
    /// Compares the files of this PC with those of the NAS.
    pub fn of(pc: &[FileStamp], nas: &[FileStamp]) -> Self {
        let nas: BTreeMap<&Path, &FileStamp> = nas.iter().map(|f| (f.path.as_path(), f)).collect();
        let mut found = Self::default();
        let mut both = 0;
        for file in pc {
            let Some(copy) = nas.get(file.path.as_path()) else {
                found.pc_only += 1;
                continue;
            };
            both += 1;
            match age((file.size, file.modified), (copy.size, copy.modified)) {
                Age::Same => {}
                Age::Newer => found.pc_newer += 1,
                Age::Older => found.nas_newer += 1,
            }
        }
        found.nas_only = nas.len() - both;
        found
    }

    /// Nothing to copy either way.
    pub fn same(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn file(path: &str, size: u64, secs: u64) -> FileStamp {
        FileStamp {
            path: path.into(),
            size,
            modified: at(secs),
        }
    }

    #[test]
    fn dates_decide_then_sizes() {
        let sub_second = at(100) + Duration::from_millis(900);
        assert_eq!(age((1, sub_second), (1, at(100))), Age::Same);
        assert_eq!(age((1, at(100)), (1, sub_second)), Age::Same);
        assert_eq!(age((1, at(100)), (2, at(100))), Age::Newer);
        assert_eq!(age((1, at(200)), (2, at(100))), Age::Newer);
        assert_eq!(age((1, at(100)), (1, at(200))), Age::Older);
    }

    #[test]
    fn counts_each_kind_of_difference() {
        let pc = [
            file("same", 1, 10),
            file("new-here", 1, 90),
            file("old-here", 1, 10),
            file("only-here", 1, 10),
        ];
        let nas = [
            file("same", 1, 10),
            file("new-here", 1, 10),
            file("old-here", 2, 90),
            file("a/only-there", 1, 10),
            file("b/only-there", 1, 10),
        ];
        let c = Comparison::of(&pc, &nas);
        assert_eq!(
            c,
            Comparison {
                nas_newer: 1,
                nas_only: 2,
                pc_newer: 1,
                pc_only: 1
            }
        );
        assert!(!c.same());
        assert!(Comparison::of(&pc, &pc).same());
    }
}
