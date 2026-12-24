//! Tests of the backup thread with a folder as the NAS: what is on the NAS at the end, the
//! question asked to the user, and stopping.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use lico_core::model::ConflictReason;
use lico_core::services::{BackupResult, DownloadKind};

use super::*;
use crate::FolderRemote;

struct Bench {
    tmp: tempfile::TempDir,
    worker: BackupWorker,
}

const GAME: &str = "setup_quest_2.0_(20).exe";
const PART: &str = "setup_quest_2.0_(20)-1.bin";
const DLC: &str = "setup_quest_dlc_2.0_(20).exe";

fn bench() -> Bench {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("nas");
    fs::create_dir_all(&base).unwrap();
    let worker = BackupWorker::start(Box::new(move || {
        Some(BackupTarget {
            remote: Arc::new(FolderRemote { base: base.clone() }),
            root: "lico".into(),
        })
    }));
    Bench {
        worker: worker.unwrap(),
        tmp,
    }
}

impl Bench {
    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn start(&self, kind: DownloadKind, files: &[(&str, &str)]) {
        self.begin(kind, files, false);
    }

    fn begin(&self, kind: DownloadKind, files: &[(&str, &str)], on_trial: bool) {
        self.worker.start(BackupRequest {
            on_trial,
            title: "Quest".into(),
            kind,
            files: files
                .iter()
                .map(|(name, text)| self.write(&format!("pc/{name}"), text))
                .collect(),
        });
    }

    /// The state once nothing moves any more.
    fn settled(&self) -> BackupState {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let state = self.worker.state();
            if !active(&state) || matches!(state, BackupState::Asking { .. }) {
                return state;
            }
            assert!(Instant::now() < end, "stuck: {state:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn after_answer(&self, replace: bool) -> BackupState {
        self.worker.answer(replace);
        while matches!(self.worker.state(), BackupState::Asking { .. }) {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.settled()
    }

    fn nas(&self, folder: &str) -> Vec<(String, String)> {
        let dir = self.tmp.path().join("nas/lico").join(folder);
        let mut found: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| {
                let name = e.file_name().into_string().unwrap();
                (name, fs::read_to_string(e.path()).unwrap())
            })
            .collect();
        found.sort();
        found
    }
}

fn done(result: BackupResult) -> BackupState {
    BackupState::Done {
        title: "Quest".into(),
        result,
    }
}

fn own(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut files: Vec<_> = files
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect();
    files.sort();
    files
}

#[test]
fn saves_a_game_then_replaces_its_older_version() {
    let b = bench();
    b.write("nas/lico/installers/quest/setup_quest_1.0_(10).exe", "old");
    b.write("nas/lico/installers/quest/notes.txt", "mine");
    let files = [(GAME, "game"), (PART, "part"), (DLC, "dlc")];
    b.start(DownloadKind::Installers, &files);
    assert_eq!(b.settled(), done(BackupResult::Sent));
    let mut wanted = files.to_vec();
    wanted.push(("notes.txt", "mine"));
    assert_eq!(b.nas("installers/quest"), own(&wanted));

    // Downloaded again: other dates, same files.
    b.start(DownloadKind::Installers, &files);
    assert_eq!(b.settled(), done(BackupResult::AlreadyThere));
    b.start(
        DownloadKind::Installers,
        &[("setup_quest_1.0_(10).exe", "old")],
    );
    let newer = BackupResult::NasNewer("2.0 (20)".into());
    assert_eq!(b.settled(), done(newer));
    assert_eq!(b.nas("installers/quest"), own(&wanted));
}

#[test]
fn asks_before_replacing_what_it_cannot_judge() {
    let b = bench();
    b.write(&format!("nas/lico/installers/quest/{GAME}"), "another");
    let files = [(GAME, "game"), (DLC, "dlc")];
    b.start(DownloadKind::Installers, &files);
    let BackupState::Asking { conflict, .. } = b.settled() else {
        panic!("{:?}", b.worker.state());
    };
    assert_eq!(conflict.reason, ConflictReason::OtherContent(GAME.into()));
    assert_eq!(b.after_answer(false), done(BackupResult::Kept));
    assert_eq!(b.nas("installers/quest"), own(&[(GAME, "another")]));

    b.start(DownloadKind::Installers, &files);
    b.settled();
    assert_eq!(b.after_answer(true), done(BackupResult::Sent));
    assert_eq!(b.nas("installers/quest"), own(&files));
}

#[test]
fn an_archive_goes_with_the_games_of_the_nas() {
    let b = bench();
    b.write("nas/lico/games/Quest-v1.0.zip", "old");
    b.write("nas/lico/games/Alba.zip", "alba");
    b.start(DownloadKind::Archive, &[("Quest-v1.1.zip", "new")]);
    assert_eq!(b.settled(), done(BackupResult::Sent));
    let wanted = own(&[("Alba.zip", "alba"), ("Quest-v1.1.zip", "new")]);
    assert_eq!(b.nas("games"), wanted);
}

/// `Quest-v1.1.zip` saved while installed, the NAS having `there`; also gives the state
/// reached before the installation ended.
fn on_trial(there: &str, verdict: Verdict) -> (Vec<String>, BackupState, BackupState) {
    let b = bench();
    b.write(&format!("nas/lico/games/{there}"), "old");
    b.begin(DownloadKind::Archive, &[("Quest-v1.1.zip", "newer")], true);
    let end = Instant::now() + Duration::from_secs(20);
    let mut before = b.worker.state();
    while !matches!(before, BackupState::Waiting { .. }) && Instant::now() < end {
        if matches!(before, BackupState::Asking { .. }) {
            b.worker.answer(true);
        }
        std::thread::sleep(Duration::from_millis(2));
        before = b.worker.state();
    }
    assert!(b.nas("games").contains(&(there.into(), "old".into())));
    b.worker
        .judge(&b.tmp.path().join("pc/Quest-v1.1.zip"), verdict);
    let after = b.settled();
    let names = b
        .nas("games")
        .into_iter()
        .map(|(name, text)| name + "=" + &text);
    (names.collect(), before, after)
}

#[test]
fn nothing_is_replaced_before_the_installation_proves_the_files() {
    let title = || "Quest".to_owned();
    let (waiting, sent) = (
        BackupState::Waiting { title: title() },
        done(BackupResult::Sent),
    );
    let (old, new) = ("Quest-v1.0.zip=old", "Quest-v1.1.zip=newer");
    let rejected = BackupState::Rejected { title: title() };
    for (verdict, left, end) in [
        (Verdict::Good, vec![new], &sent),
        (Verdict::Bad, vec![old], &rejected),
        (Verdict::Unknown, vec![old, new], &sent),
    ] {
        let (files, before, after) = on_trial("Quest-v1.0.zip", verdict);
        assert_eq!((files, &before, &after), (own_names(&left), &waiting, end));
    }
    // Same name, and the user said to replace it.
    let stopped = BackupState::Cancelled { title: title() };
    for (verdict, left, end) in [
        (Verdict::Good, new, &sent),
        (Verdict::Bad, "Quest-v1.1.zip=old", &rejected),
        (Verdict::Unknown, "Quest-v1.1.zip=old", &stopped),
    ] {
        let (files, _, after) = on_trial("Quest-v1.1.zip", verdict);
        assert_eq!((files, &after), (own_names(&[left]), end));
    }
}

fn own_names(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn stops_and_goes_on_with_the_next_one() {
    let b = bench();
    b.worker.cancel();
    b.write(&format!("nas/lico/installers/quest/{GAME}"), "another");
    b.start(DownloadKind::Installers, &[(GAME, "game")]);
    b.settled();
    // Queued while the question waits.
    b.start(DownloadKind::Archive, &[("Alba.zip", "alba")]);
    b.worker.cancel();
    while b.worker.state() != done(BackupResult::Sent) {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(b.nas("games"), own(&[("Alba.zip", "alba")]));
    assert_eq!(b.nas("installers/quest"), own(&[(GAME, "another")]));
}

#[test]
fn says_why_it_failed() {
    let worker = BackupWorker::start(Box::new(|| None)).unwrap();
    let (heard, told) = mpsc::channel();
    let heard = Mutex::new(heard);
    worker.listen(Box::new(move || {
        let _ = lock(&heard).send(());
    }));
    worker.start(BackupRequest {
        on_trial: false,
        title: "Quest".into(),
        kind: DownloadKind::Archive,
        files: vec![Path::new("/a.zip").into()],
    });
    let end = Instant::now() + Duration::from_secs(20);
    while active(&worker.state()) && Instant::now() < end {
        let _ = told.recv_timeout(Duration::from_secs(1));
    }
    assert!(matches!(
        worker.state(),
        BackupState::Failed { error, .. } if error.problem == RemoteProblem::NotConfigured
    ));
}
