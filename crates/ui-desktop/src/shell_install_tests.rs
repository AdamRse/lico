//! Wiring tests of the "Install a game" and "Copy on the NAS" panels, in the window built by
//! `shell_tests`.

use lico_core::model::{BackupConflict, ConflictReason, InstalledGame, NativeGame};
use lico_core::services::{BackupState, InstallProblem, InstallState, Verdict};

use super::*;
use crate::generated::{BackupPage, InstallPage};

#[test]
fn installs_a_game_and_shows_it() {
    let d = desktop();
    let page = d.ui.global::<InstallPage>();
    page.set_file("/elsewhere/quest.exe".into());
    page.invoke_look();
    assert_eq!(
        (page.get_problem(), page.get_game_options().row_count()),
        (20, 0)
    );
    // The program of a game already installed: goes on in the editor.
    page.set_open(true);
    page.invoke_add_program();
    let library = d.ui.global::<LibraryPage>();
    assert!(library.get_editing() && !page.get_open());
    assert_eq!(library.get_command(), "/elsewhere/quest.exe");
    assert_eq!(library.get_title_text(), "quest");
    assert_eq!(library.get_runner_index(), 1, "Proton");
    library.invoke_cancel();

    page.set_file("/downloads/setup_quest_one.exe".into());
    page.invoke_look();
    assert_eq!(page.get_problem(), 0);
    assert_eq!(page.get_instead_of(), "setup_quest_one.exe");
    assert_eq!(page.get_starts_with(), "setup_quest.exe");
    assert!(!page.get_nas(), "no NAS set up");
    assert_eq!(page.get_title_text(), "Quest");
    assert_eq!(page.get_dir(), "/games/Quest");
    page.invoke_tick(0, false, page.get_addons());
    page.set_title_text(" My quest ".into());
    page.invoke_install();
    assert_eq!(page.get_stage(), 1);
    {
        let requests = d.installer.requests.lock().unwrap();
        assert_eq!(requests[0].title, "My quest");
        assert!(requests[0].addons.is_empty(), "unticked");
        assert_eq!(requests[0].runner.name, "Proton");
    }
    assert!(d.backup.requests.lock().unwrap().is_empty());
    page.invoke_cancel();
    assert!(*d.installer.cancelled.lock().unwrap());

    d.repos
        .upsert_game(&Game::new(SourceId::NATIVE, "quest", "My quest"))
        .unwrap();
    *d.installer.state.lock().unwrap() = InstallState::Done {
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
