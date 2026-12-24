//! Tests of the NAS thread: jobs run in order and report events; a disabled NAS answers.

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use lico_core::model::{Game, SaveLocation, SaveOrigin, SourceId, SyncState};
use lico_core::services::GameRepository;
use lico_core::testing::{FixedClock, MemoryProfiles, MemoryRepos, StaticSaveLocator};
use saves::{SaveService, Versioner};

use super::*;
use crate::{FolderRemote, SystemRunner};

fn setup(tmp: &Path, repos: &Arc<MemoryRepos>) -> NasSetup {
    let save = tmp.join("save.dat");
    let saves = Arc::new(SaveService {
        locators: vec![Arc::new(StaticSaveLocator {
            name: "manual".into(),
            locations: vec![SaveLocation {
                path: save,
                origin: SaveOrigin::Manual,
            }],
            fail: false,
        })],
        repo: repos.clone(),
        versioner: Versioner {
            repo: repos.clone(),
            dir: tmp.join("versions"),
            keep: 10,
            max_bytes: 1 << 20,
            clock: Arc::new(FixedClock::at(100)),
        },
    });
    NasSetup {
        saves: SaveSync {
            remote: Arc::new(FolderRemote {
                base: tmp.join("nas"),
            }),
            saves,
            games: repos.clone(),
            states: repos.clone(),
            clock: Arc::new(FixedClock::at(200)),
            root: "saves".into(),
            keep: 5,
        },
        library: LibrarySync {
            remote: Arc::new(FolderRemote {
                base: tmp.join("nas"),
            }),
            root: "".into(),
            games: repos.clone(),
            profiles: Arc::new(MemoryProfiles::default()),
            profiles_dir: tmp.join("profiles"),
            templates: Vec::new(),
            apps_dir: tmp.join("apps"),
            installed: Arc::new(|_| true),
            games_dir: tmp.join("games"),
            windows_runner: Arc::new(|| None),
            runner: Arc::new(SystemRunner::default()),
            scratch: tmp.join("cache"),
            home: None,
        },
    }
}

fn listen(worker: &NasWorker) -> mpsc::Receiver<NasEvent> {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    worker.listen(Box::new(move |e| {
        let _ = tx.lock().unwrap().send(e);
    }));
    rx
}

fn until_idle(rx: &mpsc::Receiver<NasEvent>) -> Vec<NasEvent> {
    let mut events = Vec::new();
    loop {
        let e = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let done = e == NasEvent::Busy(false);
        events.push(e);
        if done {
            return events;
        }
    }
}

#[test]
fn a_finished_game_is_sent_and_reported() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("nas")).unwrap();
    fs::write(tmp.path().join("save.dat"), "x").unwrap();
    let repos = Arc::new(MemoryRepos::default());
    let game = Game::new(SourceId::NATIVE, "g", "G");
    repos.upsert_game(&game).unwrap();
    let path = tmp.path().to_owned();
    let r = repos.clone();
    let worker = NasWorker::start(Box::new(move || Some(setup(&path, &r)))).unwrap();
    let rx = listen(&worker);
    setup(tmp.path(), &repos)
        .saves
        .saves
        .snapshot_now(&game)
        .unwrap();

    worker.after_end(&game);
    let events = until_idle(&rx);
    let states: Vec<SyncState> = events
        .iter()
        .filter_map(|e| match e {
            NasEvent::State(s) => Some(s.state),
            _ => None,
        })
        .collect();
    assert_eq!(events[0], NasEvent::Busy(true));
    assert_eq!(states, [SyncState::Pending, SyncState::Synced]);

    worker.request(NasJob::SyncWaiting);
    let events = until_idle(&rx);
    assert!(events.contains(&NasEvent::Synced {
        sent: 0,
        waiting: 0
    }));
    worker.request(NasJob::Items);
    let events = until_idle(&rx);
    assert!(matches!(&events[1], NasEvent::Items(Ok(_))));

    // Another folder on the NAS: everything is sent again.
    setup(tmp.path(), &repos).saves.resend_all();
    worker.request(NasJob::SyncWaiting);
    assert!(until_idle(&rx).contains(&NasEvent::Synced {
        sent: 1,
        waiting: 0
    }));
}

#[test]
fn a_disabled_nas_answers_not_configured() {
    let worker = NasWorker::start(Box::new(|| None)).unwrap();
    let rx = listen(&worker);
    worker.request(NasJob::Check);
    let events = until_idle(&rx);
    assert!(matches!(
        &events[1],
        NasEvent::Checked(Err(e)) if e.problem == RemoteProblem::NotConfigured
    ));
}
