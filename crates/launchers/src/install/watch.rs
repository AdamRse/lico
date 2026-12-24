//! Follows a silent installer from outside: `Meter` estimates its progress from the size of the
//! folders it fills, `LogReader` reads its log for the questions nobody can see (a missing file
//! makes it wait forever). Read-only.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use crate::builds::tree;

/// Bytes written per byte of installer: GOG's installers unpack to a temporary folder first,
/// then to the game's (measured: 1.87 with REANIMAL). Only used for the estimate.
const WRITTEN_PER_BYTE: f64 = 1.9;

/// Bytes unpacked per byte of archive. A guess, only used for the estimate.
const UNPACKED_PER_BYTE: f64 = 1.4;

/// Progress of one installer.
pub struct Meter {
    /// Folder of the game, and the one holding the temporary files.
    folders: [PathBuf; 2],
    start: [u64; 2],
    /// Largest sizes seen: the temporary files are removed at the end.
    most: [u64; 2],
    expected: f64,
}

impl Meter {
    /// For an installer of `bytes`, about to start.
    pub fn new(game: PathBuf, temporary: PathBuf, bytes: u64) -> Self {
        let folders = [game, temporary];
        let start = folders.each_ref().map(|f| tree::size(f));
        Self {
            folders,
            start,
            most: start,
            expected: (bytes as f64 * WRITTEN_PER_BYTE).max(1.0),
        }
    }

    /// For an archive of `bytes`, about to be unpacked in `folder`.
    pub fn unpacking(folder: PathBuf, bytes: u64) -> Self {
        let mut meter = Self::new(folder, PathBuf::new(), 0);
        meter.expected = (bytes as f64 * UNPACKED_PER_BYTE).max(1.0);
        meter
    }

    /// Part done, 0 to 1. Never goes back.
    pub fn fraction(&mut self) -> f64 {
        let mut written = 0;
        for i in 0..self.folders.len() {
            self.most[i] = self.most[i].max(tree::size(&self.folders[i]));
            written += self.most[i] - self.start[i];
        }
        (written as f64 / self.expected).min(1.0)
    }
}

/// Reads what Inno Setup adds to its log.
pub struct LogReader {
    file: PathBuf,
    read: u64,
    /// Start of a line not written to its end yet.
    partial: Vec<u8>,
    in_message: bool,
    /// File of the download the installer asks for.
    pub wanted: Option<String>,
    /// It gave up before installing anything: what an add-on does without its game.
    pub refused: bool,
    /// Last message it wanted to show.
    pub message: Option<String>,
}

impl LogReader {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            read: 0,
            partial: Vec::new(),
            in_message: false,
            wanted: None,
            refused: false,
            message: None,
        }
    }

    /// Reads the new lines, if any.
    pub fn update(&mut self) {
        let Ok(mut file) = File::open(&self.file) else {
            return;
        };
        let added = file
            .seek(SeekFrom::Start(self.read))
            .and_then(|_| file.read_to_end(&mut self.partial));
        self.read += added.unwrap_or(0) as u64;
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else {
            return;
        };
        let rest = self.partial.split_off(end + 1);
        let lines = std::mem::replace(&mut self.partial, rest);
        for line in String::from_utf8_lossy(&lines).lines() {
            self.line(line);
        }
    }

    fn line(&mut self, line: &str) {
        if let Some((_, file)) = line.split_once("Asking user for new disk containing \"") {
            self.wanted = Some(file.trim_end_matches(['"', '.']).to_owned());
        }
        self.refused |= line.contains("InitializeSetup raised an exception")
            || line.contains("InitializeSetup returned False");
        // The text of a message is on the next line. Two writings: "Message box (OK):" and
        // "Defaulting to OK for suppressed message box (OK):".
        if std::mem::replace(&mut self.in_message, line.contains("essage box (")) {
            self.message = Some(line.trim().to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn progress_counts_both_folders_and_never_goes_back() {
        let tmp = tempfile::tempdir().unwrap();
        let (game, temp) = (tmp.path().join("game"), tmp.path().join("temp"));
        fs::create_dir_all(&temp).unwrap();
        fs::write(temp.join("before"), [0; 500]).unwrap();
        let mut meter = Meter::new(game.clone(), temp.clone(), 1000);
        assert_eq!(meter.fraction(), 0.0);
        fs::write(temp.join("chunk"), [0; 950]).unwrap();
        assert!((meter.fraction() - 0.5).abs() < 0.001);
        fs::remove_file(temp.join("chunk")).unwrap();
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("data"), [0; 475]).unwrap();
        assert!((meter.fraction() - 0.75).abs() < 0.001);
        fs::write(game.join("more"), [0; 9000]).unwrap();
        assert_eq!(meter.fraction(), 1.0);
    }

    #[test]
    fn reads_questions_written_in_pieces() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.txt");
        let mut log = LogReader::new(path.clone());
        log.update();
        let mut file = File::create(&path).unwrap();
        write!(file, "2026   Log opened.\r\n2026   Asking user for new di").unwrap();
        log.update();
        assert_eq!(log.wanted, None);
        write!(file, "sk containing \"setup_a_(1)-4.bin\".\r\n").unwrap();
        write!(
            file,
            "2026   Message box (OK):\r\n      Fichier introuvable.\r\n2026   User chose OK.\r\n"
        )
        .unwrap();
        log.update();
        assert_eq!(log.wanted.as_deref(), Some("setup_a_(1)-4.bin"));
        assert_eq!(log.message.as_deref(), Some("Fichier introuvable."));
        assert!(!log.refused);
    }

    /// Log of a real add-on started without its game.
    #[test]
    fn sees_an_installer_giving_up() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.txt");
        fs::write(
            &path,
            "t   InitializeSetup raised an exception (fatal).\r\nt   Got EAbort exception.\r\n\
             t   Defaulting to OK for suppressed message box (OK):\r\n     Runtime Error (at 210:262):\r\n",
        )
        .unwrap();
        let mut log = LogReader::new(path);
        log.update();
        assert!(log.refused);
        assert_eq!(log.message.as_deref(), Some("Runtime Error (at 210:262):"));
    }
}
