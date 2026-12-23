//! Tests of the background work: daily check, installation, change of build, removal, failures.

use lico_core::services::{GameHooks, GameRepository, ProtonControl};

use super::super::testing::{DAY as DAY_S, Setup, TODAY, setup};
use super::*;

const NEW: &str = "GE-Proton11-19";
const OLDER: &str = "GE-Proton11-17";

fn active(s: &Setup) -> Option<String> {
    s.builds.parts.store.state().active
}

fn installed(s: &Setup) -> Vec<String> {
    s.builds.parts.store.installed()
}

fn days(s: &Setup, n: u64) {
    s.clock.advance(Duration::from_secs(n * DAY_S));
}

#[test]
fn installs_the_first_build_and_checks_once_a_day() {
    let s = setup(None);
    s.source.publish(NEW, 9);
    s.source.publish(OLDER, 17);
    let changes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&changes);
    s.builds.listen(Box::new(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    s.builds.work().unwrap();
    assert_eq!(active(&s).as_deref(), Some(NEW));
    assert_eq!(installed(&s), [NEW]);
    assert_eq!(s.source.asked(), ["list", NEW]);
    assert!(changes.load(std::sync::atomic::Ordering::SeqCst) > 0);
    let status = s.builds.status();
    assert_eq!(status.recommended.unwrap().name, NEW);
    assert_eq!(status.download, None);

    s.builds.work().unwrap();
    assert!(s.source.asked().is_empty());
    assert_eq!(s.builds.next_look(), DAY);
    days(&s, 1);
    s.builds.work().unwrap();
    assert_eq!(s.source.asked(), ["list"]);
}

#[test]
fn changes_after_30_days_and_leaves_a_withdrawn_build_at_once() {
    let s = setup(None);
    s.source.publish(OLDER, 17);
    s.builds.work().unwrap();
    s.source.publish(NEW, 9);
    days(&s, 2);
    s.builds.work().unwrap();
    assert_eq!(active(&s).as_deref(), Some(OLDER));
    days(&s, 30);
    s.builds.work().unwrap();
    assert_eq!(active(&s).as_deref(), Some(NEW));
    assert_eq!(installed(&s), [NEW, OLDER], "the previous one stays");
    s.source.withdraw(NEW);
    days(&s, 1);
    s.builds.work().unwrap();
    assert_eq!(active(&s).as_deref(), Some(OLDER));
    assert!(s.builds.parts.store.state().withdrawn.contains(NEW));
}

#[test]
fn offline_or_stopped_goes_on_later() {
    let s = setup(None);
    assert!(matches!(s.builds.work(), Err(Failure::Failed(_))));
    assert_eq!(s.builds.parts.store.state().last_check, 0, "asked again");
    s.source.publish(NEW, 9);
    let game = s.game("a", "GE-Proton-latest", "p/a");
    s.builds.before_launch(&game);
    assert_eq!(s.builds.work(), Err(Failure::Stopped));
    assert!(installed(&s).is_empty());
    s.builds.after_end(&game);
    s.source.asked();
    s.builds.work().unwrap();
    assert_eq!(s.source.asked(), [NEW], "the list is not read twice");
    assert_eq!(active(&s).as_deref(), Some(NEW));
}

#[test]
fn allowed_during_a_game_it_installs_but_removes_nothing() {
    let s = setup(None);
    s.activate(OLDER);
    let game = s.game("a", "GE-Proton-latest", "p/a");
    s.write("data/prefix-copies/x-new/file", "being copied");
    s.builds.before_launch(&game);
    *s.during_games.lock().unwrap() = true;
    s.builds.wake();
    s.source.publish(NEW, 9);
    days(&s, 31);
    s.builds.work().unwrap();
    assert_eq!(active(&s).as_deref(), Some(NEW));
    // Turned off meanwhile: the build of the running game stays until it ends.
    *s.auto.lock().unwrap() = false;
    s.builds.work().unwrap();
    assert_eq!(installed(&s), [NEW, OLDER]);
    assert_eq!(s.read("data/prefix-copies/x-new/file"), "being copied");

    s.builds.after_end(&game);
    s.builds.work().unwrap();
    assert!(installed(&s).is_empty());
    assert!(!s.root.path().join("data/prefix-copies/x-new").exists());
}

#[test]
fn a_candidate_withdrawn_before_its_download_is_dropped() {
    let s = setup(None);
    s.source.publish(NEW, 9);
    s.source.withdraw(NEW);
    s.builds.parts.store.update(|st| {
        st.candidate = Some(NEW.into());
        st.last_check = TODAY;
    });
    assert!(s.builds.work().is_err());
    assert_eq!(s.builds.parts.store.state().candidate, None);
    assert!(installed(&s).is_empty());
}

#[test]
fn keeps_only_what_games_need() {
    let s = setup(None);
    let mut pinned = s.game("a", "GE-Proton-latest", "p/a");
    proton::set_pinned(&mut pinned, Some("GE-Proton9-1"));
    s.repos.upsert_game(&pinned).unwrap();
    s.source.publish("GE-Proton9-1", 400);
    for name in ["GE-Proton8-1", "GE-Proton8-2", OLDER, NEW] {
        s.activate(name);
    }
    let script = s.builds.parts.store.script("GE-Proton8-2").unwrap();
    let mut native = Game::new(SourceId::NATIVE, "n", "N");
    native
        .attributes
        .insert("runner_path".into(), script.to_string_lossy().into_owned());
    s.repos.upsert_game(&native).unwrap();

    s.builds.work().unwrap();
    // Fetched for the pinned game; 8-1 belongs to nobody.
    assert_eq!(installed(&s), [NEW, OLDER, "GE-Proton9-1", "GE-Proton8-2"]);

    // Turned off: only what games were given.
    *s.auto.lock().unwrap() = false;
    s.builds.work().unwrap();
    assert_eq!(installed(&s), ["GE-Proton9-1", "GE-Proton8-2"]);
    pinned.installed = false;
    s.repos.upsert_game(&pinned).unwrap();
    s.builds.work().unwrap();
    assert_eq!(installed(&s), ["GE-Proton8-2"]);
}

#[test]
fn heroics_own_build_is_not_downloaded_again() {
    let s = setup(None);
    let mut game = s.game("a", "GE-Proton-latest", "p/a");
    proton::set_pinned(&mut game, Some(super::super::testing::HEROIC));
    s.repos.upsert_game(&game).unwrap();
    s.source.publish(NEW, 9);
    s.builds.work().unwrap();
    assert_eq!(installed(&s), [NEW]);
}

#[test]
fn the_thread_ends_with_its_guard() {
    let s = setup(None);
    let builds = Arc::new(s.builds);
    let worker = ProtonWorker::start(Arc::clone(&builds)).unwrap();
    builds.wake();
    drop(worker);
    assert!(builds.stop.closing());
    // The thread drops its handle when it ends.
    let ended = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        Arc::strong_count(&builds) == 1
    });
    assert!(ended);
}
