//! Wiring tests of the "Add a game" and "Copy on the NAS" panels, in the window built by
//! `shell_tests`.

use lico_core::model::{BackupConflict, ConflictReason, InstalledGame, NativeGame};
use lico_core::services::{BackupState, InstallProblem, InstallState, Verdict};

use super::*;
use crate::generated::{BackupPage, InstallPage};

#[test]
fn installs_a_game_and_shows_it() {
    let d = desktop();
    let page = d.ui.global::<InstallPage>();
    page.set_file("/downloads/setup_quest_one.exe".into());
    page.invoke_look();
    assert_eq!(page.get_problem(), 0);
    assert_eq!(page.get_instead_of(), "setup_quest_one.exe");
    assert_eq!(page.get_starts_with(), "setup_quest.exe");
    assert!(!page.get_nas(), "no NAS set up");
    assert_eq!(page.get_title_text(), "Quest");
    assert_eq!(page.get_dir(), "/games/Quest");
    assert_eq!((page.get_known(), page.get_store()), (0, "".into()));
    page.invoke_tick(0, false, page.get_addons());
    page.set_title_text(" My quest ".into());
    page.invoke_install();
    assert_eq!(page.get_stage(), 1);
    {
        let requests = d.installer.requests.lock().unwrap();
        assert_eq!(requests[0].title, "My quest");
        assert!(requests[0].addons.is_empty(), "unticked");
        assert_eq!(requests[0].runner.name, "Proton");
        assert!(requests[0].replaces.is_none());
    }
    assert!(d.backup.requests.lock().unwrap().is_empty());
    page.invoke_cancel();
    assert!(*d.installer.cancelled.lock().unwrap());

    d.repos
        .upsert_game(&Game::new(SourceId::NATIVE, "quest", "My quest"))
        .unwrap();
    *d.installer.state.lock().unwrap() = InstallState::Done {
        game: GameId::new(&SourceId::NATIVE, "quest"),
        title: "My quest".into(),
        failed: vec!["Quest: One".into()],
        programs: None,
    };
    page.invoke_refresh();
    page.invoke_refresh();
    assert_eq!(
        (page.get_stage(), page.get_failed_addons()),
        (2, "Quest: One".into())
    );
    assert_eq!(d.ui.global::<LibraryPage>().get_games().row_count(), 3);
    assert_eq!(d.lookups.load(Ordering::SeqCst), 1, "looked up once");
    page.invoke_open_sheet();
    assert_eq!(d.ui.global::<GameSheet>().get_title(), "My quest");
}

/// Opens the panel on `file`, with `games` in the library.
fn opened<'a>(d: &'a Desktop, games: &[Game], file: &str) -> InstallPage<'a> {
    for game in games {
        d.repos.upsert_game(game).unwrap();
    }
    let page = d.ui.global::<InstallPage>();
    page.set_file(file.into());
    page.invoke_opened();
    page
}

#[test]
fn a_game_already_there_is_installed_again_with_its_saves() {
    let d = desktop();
    let mut quest = Game::new(SourceId::NATIVE, "mine", "QUEST");
    quest.install_dir = Some("/other/Quest".into());
    quest.attributes.insert("gog_id".into(), "1".into());
    let page = opened(&d, &[quest], "/downloads/setup_quest.exe");
    assert_eq!((page.get_known(), page.get_left_dir()), (1, "".into()));
    assert_eq!(page.get_title_text(), "QUEST");
    assert_eq!(page.get_dir(), "/other/Quest", "where it is");
    assert!(page.get_keep_saves());
    page.invoke_install();
    page.set_keep_saves(false);
    page.invoke_install();
    {
        let requests = d.installer.requests.lock().unwrap();
        let asked = |i: usize| {
            let old = requests[i].replaces.as_ref().unwrap();
            (old.game.to_string(), old.keep_saves)
        };
        assert_eq!(asked(0), ("native:mine".into(), true));
        assert_eq!(asked(1), ("native:mine".into(), false));
    }
    page.invoke_look();
    assert!(
        page.get_keep_saves(),
        "kept unless said otherwise each time"
    );
}

#[test]
fn a_ready_game_is_added_and_never_twice() {
    let d = desktop();
    let page = opened(&d, &[], "/elsewhere/fern.exe");
    assert_eq!((page.get_kind(), page.get_known()), (3, 0));
    assert!(page.get_either() && page.get_can_start());
    page.invoke_game_changed(0);
    assert_eq!((page.get_kind(), page.get_dir()), (2, "/games/fern".into()));

    let mut fern = Game::new(SourceId::NATIVE, "fern", "Fern");
    fern.attributes
        .insert("command".into(), "/elsewhere/fern.exe".into());
    opened(&d, &[fern], "/elsewhere/fern.exe");
    assert_eq!(page.get_known(), 2, "this very file");
    page.set_file("/new/fern.exe".into());
    page.invoke_look();
    assert_eq!(page.get_known(), 3, "the same game, elsewhere");
    page.set_file("/new/other.exe".into());
    page.invoke_look();
    assert_eq!(page.get_known(), 0);
    page.set_title_text("fern".into());
    page.invoke_title_edited();
    assert_eq!(page.get_known(), 3, "told by its name");
}

#[test]
fn a_game_of_a_store_is_told_before() {
    let d = desktop();
    // Installed by the store since the window was opened: the scanner finds it.
    let page = opened(&d, &[], "/elsewhere/PORTAL.exe");
    assert_eq!(page.get_store(), "steam");
    assert_eq!(page.get_store_title(), "Portal");
    assert_eq!((page.get_known(), page.get_can_start()), (0, true));
    page.set_title_text("Another game".into());
    page.invoke_title_edited();
    assert_eq!(page.get_store(), "steam", "the file still says so");
}

/// The panel with `Quest` found, and a NAS.
fn with_nas(d: &Desktop) -> InstallPage<'_> {
    d.settings.nas_on.set(true);
    let page = d.ui.global::<InstallPage>();
    page.set_file("/downloads/setup_quest.exe".into());
    page.invoke_look();
    page
}

#[test]
fn saves_the_game_on_the_nas_while_installing_it() {
    let d = desktop();
    let page = with_nas(&d);
    assert!(page.get_nas() && page.get_keep_copy());
    assert_eq!(page.get_instead_of(), "");
    page.invoke_tick(0, false, page.get_addons());
    page.invoke_install();
    assert_eq!(d.installer.requests.lock().unwrap().len(), 1);
    {
        let saved = d.backup.requests.lock().unwrap();
        assert_eq!(saved[0].files.len(), 2, "add-ons not installed are saved");
    }
    // The user's cancellation is only about the installation, and proves nothing.
    *d.installer.state.lock().unwrap() = InstallState::Cancelled;
    page.invoke_refresh();
    let verdicts = || -> Vec<Verdict> {
        let told = d.backup.verdicts.lock().unwrap();
        told.iter().map(|(_, verdict)| *verdict).collect()
    };
    assert_eq!(verdicts(), [Verdict::Unknown]);
    // A file is missing: what is saved could not be installed.
    page.invoke_install();
    let missing = InstallProblem::MissingPart("setup_quest-2.bin".into());
    *d.installer.state.lock().unwrap() = InstallState::Failed(missing);
    page.invoke_refresh();
    page.invoke_refresh();
    assert_eq!(verdicts(), [Verdict::Unknown, Verdict::Bad]);
    assert!(!*d.backup.cancelled.lock().unwrap());
    assert_eq!(page.get_problem(), 12);

    // Not wanted, remembered; or only the copy.
    page.set_keep_copy(false);
    page.invoke_keep_changed();
    assert_eq!(*d.settings.saved.borrow(), ["keep installers"]);
    page.invoke_install();
    assert_eq!(d.backup.requests.lock().unwrap().len(), 2);
    page.invoke_save_only();
    assert_eq!(d.backup.requests.lock().unwrap().len(), 3);
    assert_eq!(d.installer.requests.lock().unwrap().len(), 3);
}

#[test]
fn a_conflict_is_asked_in_its_own_panel() {
    let d = desktop();
    let page = d.ui.global::<BackupPage>();
    *d.backup.state.lock().unwrap() = BackupState::Asking {
        title: "Quest".into(),
        conflict: BackupConflict {
            reason: ConflictReason::AddonsOnlyOnNas(vec!["One".into(), "Two".into()]),
            pc: "2.0".into(),
            nas: "1.0".into(),
        },
    };
    page.invoke_refresh();
    assert_eq!((page.get_stage(), page.get_reason()), (3, 3));
    assert_eq!(page.get_detail(), "One, Two");
    page.invoke_answer(true);
    assert_eq!(*d.backup.answers.lock().unwrap(), [true]);
    *d.backup.state.lock().unwrap() = BackupState::Sending {
        title: "Quest".into(),
        percent: 40,
        stopping: false,
    };
    page.invoke_refresh();
    assert_eq!((page.get_stage(), page.get_percent()), (2, 40));
    page.invoke_cancel();
    assert!(*d.backup.cancelled.lock().unwrap());
}

#[test]
fn the_program_of_an_unpacked_game_can_be_changed() {
    let d = desktop();
    let page = with_nas(&d);
    page.invoke_install();
    let mut game = Game::new(SourceId::NATIVE, "alba", "Alba");
    game.attributes
        .insert("nas_folder".into(), "/games/alba".into());
    d.repos.upsert_game(&game).unwrap();
    *d.installer.state.lock().unwrap() = InstallState::Done {
        game: game.id.clone(),
        title: "Alba".into(),
        failed: Vec::new(),
        programs: Some(InstalledGame {
            game: game.id.clone(),
            programs: vec!["a.exe".into(), "b.exe".into()],
            chosen: 0,
        }),
    };
    page.invoke_refresh();
    assert_eq!((page.get_stage(), page.get_programs().row_count()), (2, 2));
    page.invoke_choose_program(1);
    let game = d.repos.game(&game.id).unwrap().unwrap();
    assert_eq!(NativeGame::from_game(&game).command, "/games/alba/b.exe");
}
