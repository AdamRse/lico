//! Shared by the tests: fake downloads, and `FakeSetup`, a process runner doing what GOG's
//! installers do with their options.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use lico_core::CoreResult;
use lico_core::model::LaunchSpec;
use lico_core::services::{ProcessRunner, RunningProcess};
use lico_core::testing::RecordingRunner;

/// A Windows program whose resources hold `title` (none if empty).
pub fn program(title: &str) -> Vec<u8> {
    let mut bytes = b"MZ".to_vec();
    if !title.is_empty() {
        let text = format!("ProductName\0\0{title}\0CompanyName\0");
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    }
    bytes
}

/// A whole `.bin` file of `size` bytes.
pub fn slice(size: u32) -> Vec<u8> {
    let mut bytes = b"idska32\x1a".to_vec();
    bytes.extend(size.to_le_bytes());
    bytes.resize(size as usize, 0);
    bytes
}

/// How the fake installer of an executable whose name contains `.0` behaves.
pub type Rule = (&'static str, Behaviour);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Behaviour {
    /// Exits with this code after writing half of its files.
    Fails(i32),
    /// Asks for this missing file and waits.
    Asks(&'static str),
    /// Runs until stopped.
    Hangs,
    /// Installs files without GOG's information.
    NoInfo,
}

/// Runs fake installers: a game (`goggame-9`, `bin/game.exe`), or an add-on (`goggame-1`) when
/// the installer's name contains `dlc`.
#[derive(Default)]
pub struct FakeSetup {
    pub rules: Vec<Rule>,
    pub specs: Mutex<Vec<LaunchSpec>>,
}

impl FakeSetup {
    /// Installers run so far.
    pub fn count(&self) -> usize {
        self.specs.lock().unwrap().len()
    }
}

/// The Linux path in the option `name` of the installer.
fn option(spec: &LaunchSpec, name: &str) -> PathBuf {
    let value = spec.args.iter().find_map(|a| a.strip_prefix(name)).unwrap();
    PathBuf::from(value.strip_prefix("Z:").unwrap().replace('\\', "/"))
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

impl ProcessRunner for FakeSetup {
    fn spawn(&self, spec: &LaunchSpec) -> CoreResult<Box<dyn RunningProcess>> {
        self.specs.lock().unwrap().push(spec.clone());
        let exe = spec.args.iter().find(|a| a.ends_with(".exe")).unwrap();
        let rule = self.rules.iter().find(|(name, _)| exe.contains(name));
        let (dir, log) = (option(spec, "/DIR="), option(spec, "/LOG="));
        write(&dir, "data.pak", "data");
        let info = |id: &str| {
            format!(
                r#"{{"gameId": "{id}", "rootGameId": "9", "playTasks": [
            {{"type": "FileTask", "isPrimary": true, "path": "bin\\game.exe", "arguments": "-x"}}]}}"#
            )
        };
        let runner = match rule.map(|(_, b)| *b) {
            Some(Behaviour::Fails(code)) => {
                fs::write(&log, "t   Message box (OK):\n  Disk error.\n").unwrap();
                RecordingRunner::exiting(code)
            }
            Some(Behaviour::Asks(file)) => {
                let line = format!("t   Asking user for new disk containing \"{file}\".\r\n");
                fs::write(&log, line).unwrap();
                RecordingRunner::blocking()
            }
            Some(Behaviour::Hangs) => RecordingRunner::blocking(),
            Some(Behaviour::NoInfo) => RecordingRunner::exiting(0),
            None if exe.contains("dlc") => {
                write(&dir, "goggame-1.info", &info("1"));
                RecordingRunner::exiting(0)
            }
            None => {
                write(&dir, "goggame-9.info", &info("9"));
                write(&dir, "bin/game.exe", "MZ");
                RecordingRunner::exiting(0)
            }
        };
        runner.spawn(spec)
    }
}
