//! Tests of a game installed again: its saves, what is left on the disk, and what is put back
//! after a failure or a crash.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use lico_core::model::native::attr;
use lico_core::model::{Game, GameId, SourceId};
use lico_core::services::{
    GameInstall, GameRepository, InstallProblem, InstallRequest, InstallState, Replaced,
};

use crate::install::testing::Behaviour;
use crate::install::tests::{Bench, bench};

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Written while playing, after the installation.
fn played(path: &Path, text: &str) {
    write(path, text);
    let later = SystemTime::now() + Duration::from_secs(60);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(later).unwrap();
}

fn again(b: &Bench, keep_saves: bool) -> InstallRequest {
    InstallRequest {
        title: "Quest II".into(),
        addons: Vec::new(),
        replaces: Some(Replaced {
            game: GameId::new(&SourceId::NATIVE, "quest"),
            keep_saves,
        }),
        ..b.request()
    }
}

fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap().flatten();
    let mut names: Vec<String> = entries
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Quest installed, with a mod and the saves of the player here and there.
fn installed() -> Bench {
    let b = bench(Vec::new());
    assert!(matches!(b.install(b.request()), InstallState::Done { .. }));
    let root = b.tmp.path();
    let mut game = b.game("quest").unwrap();
    game.attributes.insert(attr::ARGS.into(), "-mine".into());
    game.attributes
        .insert("gamepad_detected".into(), "full".into());
    b.games.upsert_game(&game).unwrap();
    write(&root.join("games/Quest/mod.pak"), "mod");
    write(&root.join("games/Quest/saves/1.sav"), "one");
    write(&root.join("prefixes/quest/pfx/user.reg"), "reg");
    write(&root.join("home/docs/quest/2.sav"), "two");
    *b.saves.places.lock().unwrap() = vec![
        root.join("games/Quest/saves"),
        root.join("home/docs/quest"),
        root.join("home"),
    ];
    b
}

#[test]
fn new_files_and_the_same_saves() {
    let b = installed();
    let root = b.tmp.path();
    let state = b.install(again(&b, true));
    assert!(matches!(&state, InstallState::Done { title, .. } if title == "Quest II"));
    assert_eq!(b.games.games().unwrap().len(), 1, "never twice");
    let game = b.game("quest").unwrap();
    assert_eq!(game.title, "Quest II");
    assert_eq!(game.attribute(attr::ARGS), Some("-mine"));
    assert_eq!(game.attribute("gamepad_detected"), None, "another title");
    let dir = root.join("games/Quest");
    assert!(!dir.join("mod.pak").exists() && dir.join("bin/game.exe").is_file());
    assert_eq!(fs::read_to_string(dir.join("saves/1.sav")).unwrap(), "one");
    assert!(root.join("prefixes/quest/pfx/user.reg").is_file());
    assert!(root.join("home/docs/quest/2.sav").is_file());
    assert_eq!(names(&root.join("games")), ["Quest"], "no leftover");
    assert!(b.saves.erased.lock().unwrap().is_empty());
}

#[test]
fn without_the_saves_nothing_is_left_but_the_users_folders() {
    let b = installed();
    let root = b.tmp.path();
    assert!(matches!(
        b.install(again(&b, false)),
        InstallState::Done { .. }
    ));
    assert!(!root.join("games/Quest/saves").exists());
    assert!(!root.join("prefixes/quest/pfx/user.reg").exists());
    assert!(!root.join("home/docs/quest").exists());
    assert!(root.join("home/docs").is_dir(), "home is never erased");
    assert_eq!(names(&root.join("games")), ["Quest"]);
    assert_eq!(names(&root.join("prefixes")), ["quest"]);
    assert_eq!(*b.saves.erased.lock().unwrap(), [5]);
}

#[test]
fn a_failure_puts_everything_back() {
    for keep in [true, false] {
        let b = installed();
        let root = b.tmp.path();
        let before = b.game("quest");
        let mut request = again(&b, keep);
        request.installer = root.join("downloads/setup_quest_dlc_one_1.0_(7).exe");
        let state = b.install(request);
        assert_eq!(state, InstallState::Failed(InstallProblem::AddonOnly));
        assert_eq!(b.game("quest"), before);
        for file in [
            "games/Quest/mod.pak",
            "games/Quest/saves/1.sav",
            "prefixes/quest/pfx/user.reg",
            "home/docs/quest/2.sav",
        ] {
            assert!(root.join(file).is_file(), "{file}");
        }
        assert_eq!(names(&root.join("games")), ["Quest"]);
        assert_eq!(names(&root.join("prefixes")), ["quest"]);
        assert!(b.saves.erased.lock().unwrap().is_empty());
    }
}

#[test]
fn a_cut_download_or_a_cancellation_changes_nothing() {
    let b = installed();
    let mut request = again(&b, false);
    request.installer = b.tmp.path().join("missing.exe");
    let state = b.install(request);
    let missing = InstallProblem::MissingPart("missing.exe".into());
    assert_eq!(state, InstallState::Failed(missing));
    assert!(b.tmp.path().join("games/Quest/mod.pak").is_file());

    let slow = bench(vec![("dlc_two", Behaviour::Hangs)]);
    let mut request = slow.request();
    request.addons.clear();
    slow.install(request);
    let kept = slow.tmp.path().join("games/Quest/mod.pak");
    write(&kept, "mod");
    slow.installer.start(slow.request());
    slow.wait(|s| matches!(s, InstallState::Running { step: 3, .. }));
    assert!(!kept.exists(), "put aside");
    slow.installer.stop();
    assert!(kept.is_file() && slow.game("quest").is_some());
}

#[test]
fn unknown_saves_are_what_was_written_while_playing() {
    let b = installed();
    b.saves.places.lock().unwrap().clear();
    let dir = b.tmp.path().join("games/Quest");
    played(&dir.join("data/slot.dat"), "played");
    played(&dir.join("data.pak"), "patched by a mod");
    played(&dir.join("hook.dll"), "mod");
    fs::File::options()
        .write(true)
        .open(dir.join("mod.pak"))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(9))
        .unwrap();
    assert!(matches!(
        b.install(again(&b, true)),
        InstallState::Done { .. }
    ));
    assert_eq!(
        fs::read_to_string(dir.join("data/slot.dat")).unwrap(),
        "played"
    );
    assert_eq!(fs::read_to_string(dir.join("data.pak")).unwrap(), "data");
    assert!(!dir.join("hook.dll").exists() && !dir.join("mod.pak").exists());
}

#[test]
fn a_game_added_by_hand_becomes_the_installed_one() {
    let b = bench(Vec::new());
    let mine = b.tmp.path().join("home/mine");
    write(&mine.join("old.exe"), "MZ");
    let mut game = Game::new(SourceId::NATIVE, "quest", "Quest");
    game.install_dir = Some(mine.clone());
    game.attributes.insert(
        attr::COMMAND.into(),
        mine.join("old.exe").to_string_lossy().into_owned(),
    );
    b.games.upsert_game(&game).unwrap();
    assert!(matches!(
        b.install(again(&b, true)),
        InstallState::Done { .. }
    ));
    assert!(mine.join("old.exe").is_file(), "not lico's folder");
    let game = b.game("quest").unwrap();
    let command = game.attribute(attr::COMMAND).unwrap();
    assert!(command.ends_with("games/Quest/bin/game.exe"), "{command}");
    assert_eq!(game.attribute(attr::RUNNER), Some("proton"));
}

#[test]
fn a_crash_is_settled_at_the_next_start() {
    let b = installed();
    let root = b.tmp.path().to_owned();
    let (dir, old) = (root.join("games/Quest"), root.join("games/.Quest.lico-old"));
    // Killed while installing.
    fs::rename(&dir, &old).unwrap();
    write(&dir.join("half"), "");
    super::recover(b.installer.parts());
    assert!(dir.join("mod.pak").is_file() && !dir.join("half").exists() && !old.exists());
    // Killed while removing the old files.
    let done = root.join("games/.Quest.lico-done");
    write(&done.join("old"), "");
    super::recover(b.installer.parts());
    assert!(!done.exists() && dir.join("mod.pak").is_file());
}
