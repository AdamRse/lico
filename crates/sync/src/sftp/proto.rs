//! The SFTP protocol, version 3 (the one every NAS speaks), as bytes: building requests
//! (`Body`), reading answers (`Reader`), file attributes and names. No I/O, no rules about files.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Requests.
pub mod ask {
    pub const INIT: u8 = 1;
    pub const OPEN: u8 = 3;
    pub const CLOSE: u8 = 4;
    pub const READ: u8 = 5;
    pub const WRITE: u8 = 6;
    pub const FSETSTAT: u8 = 10;
    pub const OPENDIR: u8 = 11;
    pub const READDIR: u8 = 12;
    pub const REMOVE: u8 = 13;
    pub const MKDIR: u8 = 14;
    pub const RMDIR: u8 = 15;
    pub const STAT: u8 = 17;
    pub const RENAME: u8 = 18;
    pub const EXTENDED: u8 = 200;
}

/// Answers.
pub mod reply {
    pub const VERSION: u8 = 2;
    pub const STATUS: u8 = 101;
    pub const HANDLE: u8 = 102;
    pub const DATA: u8 = 103;
    pub const NAME: u8 = 104;
    pub const ATTRS: u8 = 105;
}

/// Codes of a `STATUS` answer.
pub mod status {
    pub const OK: u32 = 0;
    pub const EOF: u32 = 1;
    pub const NO_SUCH_FILE: u32 = 2;
    pub const PERMISSION_DENIED: u32 = 3;
}

/// Flags of `OPEN`.
pub mod open {
    pub const READ: u32 = 1;
    pub const WRITE: u32 = 2;
    pub const CREATE: u32 = 8;
}

const HAS_SIZE: u32 = 1;
const HAS_OWNER: u32 = 2;
const HAS_MODE: u32 = 4;
const HAS_TIMES: u32 = 8;
const HAS_EXTENDED: u32 = 0x8000_0000;

/// The body of a request, built piece by piece.
#[derive(Debug, Default, Clone)]
pub struct Body(pub Vec<u8>);

impl Body {
    pub fn u32(mut self, n: u32) -> Self {
        self.0.extend(n.to_be_bytes());
        self
    }

    pub fn u64(mut self, n: u64) -> Self {
        self.0.extend(n.to_be_bytes());
        self
    }

    /// Bytes with their length first.
    pub fn bytes(mut self, bytes: &[u8]) -> Self {
        // Callers never exceed a chunk or a path.
        let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        self.0.extend(len.to_be_bytes());
        self.0.extend(bytes);
        self
    }

    pub fn path(self, path: &Path) -> Self {
        self.bytes(path.as_os_str().as_bytes())
    }

    /// Attributes to set: rights and modification time.
    pub fn attrs(self, mode: Option<u32>, modified: Option<SystemTime>) -> Self {
        let mut flags = 0;
        if mode.is_some() {
            flags |= HAS_MODE;
        }
        if modified.is_some() {
            flags |= HAS_TIMES;
        }
        let mut body = self.u32(flags);
        if let Some(mode) = mode {
            body = body.u32(mode);
        }
        if let Some(time) = modified {
            let secs = time
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX));
            body = body.u32(secs).u32(secs);
        }
        body
    }
}

/// What the NAS says of a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attrs {
    pub size: u64,
    /// Kind and rights (`st_mode`); 0 when not told.
    pub mode: u32,
    pub modified: u32,
}

impl Attrs {
    fn kind(self) -> u32 {
        self.mode & 0o170_000
    }

    pub fn is_dir(self) -> bool {
        self.kind() == 0o040_000
    }

    pub fn is_file(self) -> bool {
        self.kind() == 0o100_000
    }

    pub fn is_link(self) -> bool {
        self.kind() == 0o120_000
    }

    pub fn time(self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(u64::from(self.modified))
    }
}

/// Reads an answer; every method is `None` when the answer is too short.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(head)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take(4)?.try_into().ok().map(u32::from_be_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.take(8)?.try_into().ok().map(u64::from_be_bytes)
    }

    pub fn bytes(&mut self) -> Option<&'a [u8]> {
        let len = self.u32()?;
        self.take(usize::try_from(len).ok()?)
    }

    pub fn text(&mut self) -> Option<String> {
        self.bytes()
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }

    pub fn attrs(&mut self) -> Option<Attrs> {
        let flags = self.u32()?;
        let mut attrs = Attrs::default();
        if flags & HAS_SIZE != 0 {
            attrs.size = self.u64()?;
        }
        if flags & HAS_OWNER != 0 {
            self.u64()?;
        }
        if flags & HAS_MODE != 0 {
            attrs.mode = self.u32()?;
        }
        if flags & HAS_TIMES != 0 {
            self.u32()?;
            attrs.modified = self.u32()?;
        }
        if flags & HAS_EXTENDED != 0 {
            for _ in 0..self.u32()? {
                self.bytes()?;
                self.bytes()?;
            }
        }
        Some(attrs)
    }

    /// The files of a `NAME` answer. Names that are not plain names (`..`, `a/b`) are dropped:
    /// a hostile server could use them to write outside the folder being copied.
    pub fn names(&mut self) -> Option<Vec<(OsString, Attrs)>> {
        let mut names = Vec::new();
        for _ in 0..self.u32()? {
            let name = self.bytes()?;
            self.bytes()?;
            let attrs = self.attrs()?;
            if !matches!(name, b"" | b"." | b"..") && !name.contains(&b'/') && !name.contains(&0) {
                names.push((OsString::from_vec(name.to_vec()), attrs));
            }
        }
        Some(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_round_trip() {
        let time = SystemTime::UNIX_EPOCH + Duration::from_millis(1_766_400_000_900);
        let body = Body::default().attrs(Some(0o100_755), Some(time)).0;
        let attrs = Reader(&body).attrs().unwrap();
        assert!(attrs.is_file() && !attrs.is_dir());
        assert_eq!(attrs.mode & 0o777, 0o755);
        assert_eq!(attrs.modified, 1_766_400_000);
        assert_eq!(Reader(&body[..6]).attrs(), None, "cut short");
    }

    #[test]
    fn names_leaving_the_folder_are_dropped() {
        let mut body = Body::default().u32(5);
        for name in [".", "..", "../../.bashrc", "a/b", "ok name"] {
            body = body.bytes(name.as_bytes()).bytes(b"-rw").attrs(None, None);
        }
        let names = Reader(&body.0).names().unwrap();
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].0, "ok name");
    }

    #[test]
    fn unknown_attributes_are_skipped() {
        let body = Body::default()
            .u32(HAS_SIZE | HAS_OWNER | HAS_EXTENDED)
            .u64(7)
            .u32(1000)
            .u32(1000)
            .u32(1)
            .bytes(b"acl@nas")
            .bytes(b"x")
            .u32(99);
        let mut reader = Reader(&body.0);
        assert_eq!(reader.attrs().unwrap().size, 7);
        assert_eq!(reader.u32(), Some(99));
    }
}
