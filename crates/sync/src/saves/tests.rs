//! Tests of `SaveSync` with real save versions (`saves::SaveService`) and a folder as the NAS:
//! sending, retention on the NAS, NAS off, conflicts and their answers, reinstalled PC.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lico_core::model::{FileStamp, Game, SaveLocation, SaveOrigin, SourceId};
use lico_core::services::{
    GameHooks, GameRepository, RemoteEntry, RemoteResult, SaveManager, TransferProgress,
    TransferReport,
};
use lico_core::testing::{FixedClock, MemoryRepos, StaticSaveLocator};
use saves::{SaveService, Versioner};

use super::*;
use crate::FolderRemote;

/// One PC: its database, versions folder and save service, sharing the NAS and save file.
struct Pc {
    repos: Arc<MemoryRepos>,
    saves: Arc<SaveService>,
    sync: SaveSync,
}

fn pc(
    tmp: &Path,
    name: &str,
    nas: Arc<dyn RemoteStorage>,
    clock: Arc<FixedClock>,
    save: &Path,
) -> Pc {
    let repos = Arc::new(MemoryRepos::default());
    let saves = Arc::new(SaveService {
        locators: vec![Arc::new(StaticSaveLocator {
            name: "manual".into(),
            locations: vec![SaveLocation {
                path: save.to_owned(),
                origin: SaveOrigin::Manual,
            }],
            fail: false,
        })],
        repo: repos.clone(),
        versioner: Versioner {
            repo: repos.clone(),
            dir: tmp.join(name).join("versions"),
            keep: 10,
            max_bytes: 1 << 20,
            clock: clock.clone(),
        },
    });
    let sync = SaveSync {
        remote: nas,
        saves: saves.clone(),
        games: repos.clone(),
        states: repos.clone(),
        clock,
        root: "lico/saves".into(),
        keep: 3,
    };
    Pc { repos, saves, sync }
}

struct World {
    tmp: tempfile::TempDir,
    nas: Arc<FolderRemote>,
    clock: Arc<FixedClock>,
    save: PathBuf,
    game: Game,
}

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("nas")).unwrap();
    let nas = Arc::new(FolderRemote {
        base: tmp.path().join("nas"),
    });
    let save = tmp.path().join("save.dat");
    fs::write(&save, "start").unwrap();
    World {
        nas,
        clock: Arc::new(FixedClock::at(1_000)),
        save,
        game: Game::new(SourceId::NATIVE, "g", "G"),
        tmp,
    }
}

impl World {
    fn pc(&self, name: &str) -> Pc {
        let p = pc(
            self.tmp.path(),
            name,
            self.nas.clone(),
            self.clock.clone(),
            &self.save,
        );
        p.repos.upsert_game(&self.game).unwrap();
        p
    }

    /// Plays: version before, saves `text`, version after.
    fn play(&self, pc: &Pc, text: &str) {
        pc.saves.before_launch(&self.game);
        self.clock.advance(Duration::from_secs(60));
        fs::write(&self.save, text).unwrap();
        pc.saves.after_end(&self.game);
        self.clock.advance(Duration::from_secs(60));
    }

    fn nas_archives(&self) -> Vec<String> {
        let dir = self.tmp.path().join("nas/lico/saves/native-g");
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(ARCHIVE))
            .collect();
        names.sort();
        names
    }
}

#[test]
fn sends_versions_and_keeps_the_newest_on_the_nas() {
    let w = world();
    let a = w.pc("a");
    w.play(&a, "one");
    let state = a.sync.sync_game(&w.game);
    assert_eq!(state.state, SyncState::Synced);
    assert!(state.synced_at.is_some());
    assert_eq!(w.nas_archives().len(), 2);
    let dir = w.tmp.path().join("nas/lico/saves/native-g");
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        4,
        "archives + descriptions"
    );
    w.play(&a, "two");
    w.play(&a, "three");
    assert_eq!(a.sync.sync_game(&w.game).state, SyncState::Synced);
    assert_eq!(w.nas_archives().len(), 3, "keep = 3 on the NAS");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 6);
    assert!(a.sync.waiting().is_empty());
}

/// A NAS that fails every call with `problem`.
struct Broken(RemoteProblem);

impl RemoteStorage for Broken {
    fn name(&self) -> &str {
        "broken"
    }
    fn check(&self, _: &Path) -> RemoteResult<()> {
        Err(RemoteError::new(self.0, "boom"))
    }
    fn pull_file(
        &self,
        _: &Path,
        _: &Path,
        _: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<()> {
        Err(RemoteError::new(self.0, "boom"))
    }
    fn tree(&self, _: &Path) -> RemoteResult<Vec<FileStamp>> {
        Err(RemoteError::new(self.0, "boom"))
    }
    fn push(
        &self,
        _: &Path,
        _: &Path,
        _: TransferOptions,
        _: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        Err(RemoteError::new(self.0, "boom"))
    }
    fn push_files(
        &self,
        _: &Path,
        _: &[String],
        _: &Path,
        _: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        Err(RemoteError::new(self.0, "boom"))
    }
    fn pull(
        &self,
        _: &Path,
        _: &Path,
        _: TransferOptions,
        _: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        Err(RemoteError::new(self.0, "boom"))
    }
    fn list(&self, _: &Path) -> RemoteResult<Vec<RemoteEntry>> {
        Err(RemoteError::new(self.0, "boom"))
    }
    fn delete(&self, _: &[PathBuf]) -> RemoteResult<()> {
        Err(RemoteError::new(self.0, "boom"))
    }
}

#[test]
fn nas_off_waits_and_errors_are_kept() {
    let w = world();
    let mut a = w.pc("a");
    w.play(&a, "one");
    assert_eq!(
        a.sync.waiting(),
        std::slice::from_ref(&w.game),
        "versions never sent"
    );
    a.sync.remote = Arc::new(Broken(RemoteProblem::Unreachable));
    assert_eq!(a.sync.sync_game(&w.game).state, SyncState::Pending);
    a.sync.remote = Arc::new(Broken(RemoteProblem::Login));
    let state = a.sync.sync_game(&w.game);
    assert_eq!(state.state, SyncState::Failed);
    assert_eq!(state.detail, "boom");
    assert_eq!(a.sync.waiting(), std::slice::from_ref(&w.game));
    a.sync.remote = w.nas.clone();
    assert_eq!(a.sync.sync_game(&w.game).state, SyncState::Synced);
    assert_eq!(a.sync.mark_pending(&w.game.id).state, SyncState::Pending);
}

#[test]
fn newer_nas_versions_from_elsewhere_ask_the_user() {
    let w = world();
    let a = w.pc("a");
    w.play(&a, "a1");
    a.sync.sync_game(&w.game);
    // Another PC (same save path) plays later and sends.
    let b = w.pc("b");
    b.sync.fetch(&w.game).unwrap();
    w.play(&b, "b1");
    b.sync.sync_game(&w.game);

    let state = a.sync.sync_game(&w.game);
    assert_eq!(state.state, SyncState::Conflict);
    assert!(state.detail.ends_with("-after-game.tar.gz"));
    // Still a conflict on the next sync until the user answers.
    assert_eq!(a.sync.sync_game(&w.game).state, SyncState::Conflict);
    assert_eq!(a.sync.mark_pending(&w.game.id).state, SyncState::Conflict);

    fs::write(&w.save, "a-local").unwrap();
    let state = a.sync.take_remote(&w.game).unwrap();
    assert_eq!(state.state, SyncState::Synced);
    assert_eq!(fs::read_to_string(&w.save).unwrap(), "b1");
    let reasons: Vec<_> = a
        .saves
        .versions(&w.game.id)
        .unwrap()
        .iter()
        .map(|v| v.reason)
        .collect();
    assert!(reasons.contains(&lico_core::model::VersionReason::BeforeRestore));
    assert_eq!(a.sync.sync_game(&w.game).state, SyncState::Synced);
}

#[test]
fn newer_saves_are_noticed_without_playing() {
    let w = world();
    let a = w.pc("a");
    w.play(&a, "one");
    a.sync.sync_game(&w.game);
    assert!(a.sync.look_for_newer().unwrap().is_empty());
    let b = w.pc("b");
    b.sync.fetch(&w.game).unwrap();
    w.play(&b, "elsewhere");
    b.sync.sync_game(&w.game);
    let found = a.sync.look_for_newer().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].state, SyncState::Conflict);
    assert!(a.sync.look_for_newer().unwrap().is_empty(), "told once");
    a.sync.take_remote(&w.game).unwrap();
    assert_eq!(fs::read_to_string(&w.save).unwrap(), "elsewhere");
}

#[test]
fn keeping_this_pc_ignores_the_nas_versions_found() {
    let w = world();
    let a = w.pc("a");
    w.play(&a, "a1");
    a.sync.sync_game(&w.game);
    let b = w.pc("b");
    w.play(&b, "b1");
    b.sync.sync_game(&w.game);
    assert_eq!(a.sync.sync_game(&w.game).state, SyncState::Conflict);
    let state = a.sync.keep_local(&w.game);
    assert_eq!(state.state, SyncState::Synced);
    assert_eq!(
        fs::read_to_string(&w.save).unwrap(),
        "b1",
        "nothing restored"
    );
    w.play(&a, "a2");
    assert_eq!(a.sync.sync_game(&w.game).state, SyncState::Synced);
}

#[test]
fn a_reinstalled_pc_gets_its_saves_back() {
    let w = world();
    let a = w.pc("a");
    w.play(&a, "precious");
    a.sync.sync_game(&w.game);
    // Fresh install: empty database and versions folder; the game starts from a new save.
    fs::write(&w.save, "new game").unwrap();
    let c = w.pc("c");
    w.play(&c, "new game 2");
    let state = c.sync.sync_game(&w.game);
    assert_eq!(
        state.state,
        SyncState::Conflict,
        "older NAS saves never seen here"
    );
    c.sync.take_remote(&w.game).unwrap();
    assert_eq!(fs::read_to_string(&w.save).unwrap(), "precious");

    let d = w.pc("d");
    assert_eq!(
        d.sync.fetch_all().unwrap(),
        3,
        "a's 2 + c's versions within keep"
    );
    assert!(!d.saves.versions(&w.game.id).unwrap().is_empty());
}
