//! Shared by the tests: fake downloads, and `FakeSetup`, a process runner doing what GOG's
//! installers do with their options and what unpacks archives does (`FakeArchives`), and saves
//! chosen by the test (`FakeSaves`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lico_core::CoreResult;
use lico_core::model::native::attr;
use lico_core::model::{
    Game, GameId, InstalledGame, LaunchSpec, SaveLocation, SaveOrigin, SaveVersion, SnapshotKind,
    SourceId, VersionReason,
};
use lico_core::services::{
    ArchiveGame, ArchiveTools, GameRepository, ProcessRunner, RemoteError, RemoteProblem,
    RemoteResult, RunningProcess, SaveManager,
};
use lico_core::testing::{MemoryRepos, RecordingRunner};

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
    /// What an installer with a window does, instead of the rules.
    pub acts: Mutex<Option<Act>>,
}

pub type Act = Box<dyn Fn(&LaunchSpec) + Send>;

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
        if spec.program == UNPACK {
            return unpack(spec).spawn(spec);
        }
        if let Some(act) = self.acts.lock().unwrap().as_ref() {
            act(spec);
            return RecordingRunner::exiting(0).spawn(spec);
        }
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

const UNPACK: &str = "unpack";

/// Archives by name: `broken`, `slow` (never ends), `gog` (holds an installer), else a game.
fn unpack(spec: &LaunchSpec) -> RecordingRunner {
    let dir = Path::new(&spec.args[1]);
    if spec.args[0].contains("gog") {
        fs::write(dir.join("setup_quest_1.0_(7).exe"), program("Quest")).unwrap();
    } else {
        write(dir, "game.exe", "MZ");
    }
    match &spec.args[0] {
        name if name.contains("broken") => RecordingRunner::exiting(2),
        name if name.contains("slow") => RecordingRunner::blocking(),
        _ => RecordingRunner::exiting(0),
    }
}

/// Opens `.zip` files; an archive named `empty` has nothing to start.
#[derive(Default)]
pub struct FakeArchives(pub Arc<MemoryRepos>);

impl ArchiveTools for FakeArchives {
    fn title(&self, name: &str) -> Option<String> {
        name.strip_suffix(".zip").map(str::to_owned)
    }

    fn command(&self, archive: &Path, dir: &Path) -> RemoteResult<(String, Vec<String>)> {
        let text = |p: &Path| p.to_string_lossy().into_owned();
        Ok((UNPACK.into(), vec![text(archive), text(dir)]))
    }

    fn content(&self, dir: &Path) -> RemoteResult<PathBuf> {
        Ok(dir.to_owned())
    }

    fn add(&self, new: &ArchiveGame) -> RemoteResult<InstalledGame> {
        fs::create_dir_all(new.folder).unwrap();
        let program = PathBuf::from("game.exe");
        fs::rename(new.content.join(&program), new.folder.join(&program)).unwrap();
        if new.title == "empty" {
            let folder = new.folder.to_string_lossy();
            return Err(RemoteError::new(RemoteProblem::NoProgram, folder));
        }
        let known = new.game.and_then(|id| self.0.game(id).unwrap());
        let mut game = known.unwrap_or_else(|| Game::new(SourceId::NATIVE, new.title, new.title));
        game.install_dir = Some(new.folder.to_owned());
        game.installed = true;
        for (key, value) in [
            (attr::NAS_FOLDER, new.folder),
            (
                attr::NAS_ARCHIVE,
                Path::new(new.archive.file_name().unwrap()),
            ),
        ] {
            let value = value.to_string_lossy().into_owned();
            game.attributes.insert(key.into(), value);
        }
        self.0.upsert_game(&game).unwrap();
        Ok(InstalledGame {
            game: game.id,
            programs: vec![program],
            chosen: 0,
        })
    }

    /// Those at the top of the folder.
    fn programs(&self, folder: &Path, _: &str) -> Vec<PathBuf> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let names = entries.map(|e| PathBuf::from(e.file_name()));
        let mut found: Vec<PathBuf> = names
            .filter(|n| n.extension().is_some_and(|x| x == "exe" || x == "sh"))
            .collect();
        found.sort();
        found
    }
}

/// Saves at places chosen by the test, whatever the game.
#[derive(Default)]
pub struct FakeSaves {
    pub places: Mutex<Vec<PathBuf>>,
    pub erased: Mutex<Vec<i64>>,
}

impl SaveManager for FakeSaves {
    fn locations(&self, _: &Game) -> Vec<SaveLocation> {
        let places = self.places.lock().unwrap();
        let location = |path: &PathBuf| SaveLocation {
            path: path.clone(),
            origin: SaveOrigin::Manifest,
        };
        places.iter().map(location).collect()
    }
    fn manual_paths(&self, _: &GameId) -> CoreResult<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn set_manual_paths(&self, _: &GameId, _: &[PathBuf]) -> CoreResult<()> {
        Ok(())
    }
    /// One version of each game.
    fn versions(&self, game: &GameId) -> CoreResult<Vec<SaveVersion>> {
        Ok(vec![SaveVersion {
            id: 5,
            game: game.clone(),
            created_at: std::time::UNIX_EPOCH,
            reason: VersionReason::Manual,
            file: "v".into(),
            size: 1,
            fingerprint: String::new(),
            locations: Vec::new(),
        }])
    }
    fn snapshot_now(&self, _: &Game) -> CoreResult<SnapshotKind> {
        Ok(SnapshotKind::NoSaves)
    }
    fn restore(&self, _: &Game, _: &SaveVersion) -> CoreResult<()> {
        Ok(())
    }
    fn delete_version(&self, version: &SaveVersion) -> CoreResult<()> {
        self.erased.lock().unwrap().push(version.id);
        Ok(())
    }
    fn versions_folder(&self, _: &GameId) -> PathBuf {
        PathBuf::new()
    }
    fn describe_versions(&self, _: &GameId) -> CoreResult<()> {
        Ok(())
    }
    fn import_versions(&self, _: &Game) -> CoreResult<usize> {
        Ok(0)
    }
}
