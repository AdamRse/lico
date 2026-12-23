//! Tests of `ProtonBuilds`: the build given to the launcher, copies before a change, going
//! back, what the UIs see.

use lico_core::services::GameRepository;

use super::super::testing::{HEROIC, Setup, setup};
use super::*;

const NEW: &str = "GE-Proton11-19";

fn script(s: &Setup, game: &Game) -> Option<String> {
    let path = s.builds.script(&s.stored(game))?;
    let folder = path.parent()?.file_name()?;
    Some(folder.to_string_lossy().into_owned())
}

/// Plays `game` with its build: Proton writes its version in the prefix.
fn play(s: &Setup, game: &Game, prefix: &str) {
    let game = s.stored(game);
    s.builds.before_launch(&game);
    if s.builds.script(&game).is_some() {
        let name = script(s, &game).unwrap();
        let version = if name == "GE-Proton-latest" {
            HEROIC
        } else {
            &name
        };
        s.write(&format!("{prefix}/version"), version);
        s.write(&format!("{prefix}/pfx/system.reg"), version);
    }
    s.builds.after_end(&game);
}

#[test]
fn replaces_heroics_latest_only() {
    let s = setup(None);
    let game = s.game("a", "GE-Proton-latest", "p/a");
    assert_eq!(script(&s, &game), None, "no build of ours yet");
    s.activate(NEW);
    assert_eq!(script(&s, &game).as_deref(), Some(NEW));
    let precise = s.game("b", "GE-Proton9-1", "p/b");
    assert_eq!(script(&s, &precise), None);
    assert!(s.builds.view(&precise).is_none());
    let mut linux = game.clone();
    linux
        .attributes
        .insert(ATTR_PLATFORM.into(), "linux".into());
    assert_eq!(s.builds.script(&linux), None);
    let steam = Game::new(lico_core::model::SourceId::STEAM, "1", "S");
    assert!(s.builds.script(&steam).is_none() && s.builds.view(&steam).is_none());

    // Chosen builds win, wherever they are; a missing one does not prevent playing.
    s.builds.choose(&game.id, Some(HEROIC)).unwrap();
    assert_eq!(script(&s, &game).as_deref(), Some("GE-Proton-latest"));
    s.builds.choose(&game.id, Some("GE-Proton11-2")).unwrap();
    assert_eq!(script(&s, &game).as_deref(), Some(NEW));
    // Turned off: Heroic's, except for chosen builds.
    *s.auto.lock().unwrap() = false;
    assert_eq!(script(&s, &game), None);
    s.builds.choose(&game.id, Some(NEW)).unwrap();
    assert_eq!(script(&s, &game).as_deref(), Some(NEW));
}

#[test]
fn copies_the_prefix_before_a_new_build_only() {
    let s = setup(None);
    let game = s.game("a", "GE-Proton-latest", "p/a");
    s.write("p/a/version", HEROIC);
    play(&s, &game, "p/a");
    assert!(
        s.events.try_recv().is_err(),
        "Heroic's own build: nothing to do"
    );
    s.activate(NEW);
    play(&s, &game, "p/a");
    assert_eq!(
        s.events.try_recv().unwrap(),
        GameEvent::CopyingPrefix(game.id.clone())
    );
    play(&s, &game, "p/a");
    // Heroic started it with its own build in between.
    s.write("p/a/version", HEROIC);
    play(&s, &game, "p/a");
    assert!(s.events.try_recv().is_err());
    // A new game has nothing to protect.
    let fresh = s.game("b", "GE-Proton-latest", "p/b");
    play(&s, &fresh, "p/b");
    assert!(s.events.try_recv().is_err());
}

#[test]
fn a_build_installed_during_a_launch_waits_for_the_next_one() {
    let s = setup(None);
    let game = s.game("a", "GE-Proton-latest", "p/a");
    s.builds.before_launch(&game);
    assert!(s.builds.stop.asked(), "downloads rest during the game");
    s.activate(NEW);
    assert_eq!(script(&s, &game), None);
    s.builds.launch_failed(&game);
    assert!(!s.builds.stop.asked());
    assert_eq!(script(&s, &game).as_deref(), Some(NEW));
}

#[test]
fn goes_back_with_the_newest_saves() {
    for save in [Some("p/a/pfx/drive_c/save"), None] {
        let s = setup(save);
        let game = s.game("a", "GE-Proton-latest", "p/a");
        let files = ["p/a/pfx/drive_c/save", "p/a/pfx/drive_c/users/me/other"];
        s.write("p/a/version", HEROIC);
        s.write("p/a/pfx/system.reg", HEROIC);
        files.iter().for_each(|f| s.write(f, "level 1"));
        assert!(s.builds.go_back(&game.id).is_err(), "nothing to go back to");
        s.activate(NEW);
        play(&s, &game, "p/a");
        files.iter().for_each(|f| s.write(f, "level 9"));
        let view = s.builds.view(&game).unwrap();
        assert_eq!(view.previous.as_deref(), Some(HEROIC));

        assert_eq!(s.builds.go_back(&game.id).unwrap(), GoneBack::Done);
        assert_eq!(s.read("p/a/pfx/system.reg"), HEROIC);
        // Known saves are kept; without any, all the user's files are.
        let kept = files.map(|f| s.read(f) == "level 9");
        assert_eq!(
            kept,
            if save.is_some() {
                [true, false]
            } else {
                [false, true]
            }
        );
        let view = s.builds.view(&s.stored(&game)).unwrap();
        assert_eq!(view.pinned.as_deref(), Some(HEROIC));
        assert_eq!(view.previous, None);
        assert_eq!(script(&s, &game).as_deref(), Some("GE-Proton-latest"));
        // Automatic again: copied again, since the prefix is the older one.
        s.builds.choose(&game.id, None).unwrap();
        while s.events.try_recv().is_ok() {}
        play(&s, &game, "p/a");
        assert!(s.events.try_recv().is_ok());
    }
}

#[test]
fn games_sharing_a_prefix_go_back_together() {
    let s = setup(None);
    let (a, b) = (
        s.game("a", "GE-Proton-latest", "p/shared"),
        s.game("b", "GE-Proton-latest", "p/shared"),
    );
    let other = s.game("c", "GE-Proton-latest", "p/c");
    s.write("p/shared/version", HEROIC);
    s.activate(NEW);
    play(&s, &a, "p/shared");
    s.builds.go_back(&a.id).unwrap();
    assert_eq!(proton::pinned(&s.stored(&b)), Some(HEROIC));
    assert_eq!(proton::pinned(&s.stored(&other)), None);
}

#[test]
fn going_back_to_a_build_that_is_gone_downloads_it_first() {
    let s = setup(None);
    let game = s.game("a", "GE-Proton-latest", "p/a");
    s.write("p/a/version", "GE-Proton11-9");
    s.activate(NEW);
    play(&s, &game, "p/a");
    assert_eq!(s.builds.go_back(&game.id).unwrap(), GoneBack::Downloading);
    let wanted = s.builds.parts.store.state().wanted;
    assert_eq!(wanted.as_deref(), Some("GE-Proton11-9"));
    assert_eq!(s.read("p/a/version"), NEW, "nothing changed yet");
    s.source.publish("GE-Proton11-9", 70);
    s.builds.work().unwrap();
    assert_eq!(s.builds.go_back(&game.id).unwrap(), GoneBack::Done);
    assert_eq!(s.builds.parts.store.state().wanted, None);
    assert_eq!(script(&s, &game).as_deref(), Some("GE-Proton11-9"));
}

#[test]
fn shows_the_builds_of_a_game() {
    let s = setup(None);
    let mut game = s.game("a", "GE-Proton-latest", "p/a");
    let view = s.builds.view(&game).unwrap();
    assert_eq!(view.automatic.name, HEROIC);
    assert!(view.automatic.released.is_some() && !view.automatic.recommended);
    s.activate(NEW);
    s.builds
        .parts
        .store
        .update(|s| s.withdrawn = [HEROIC.to_owned()].into());
    proton::set_pinned(&mut game, Some("GE-Proton11-2"));
    s.repos.upsert_game(&game).unwrap();
    let view = s.builds.view(&game).unwrap();
    let names: Vec<_> = view.builds.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, [NEW, "GE-Proton11-2", HEROIC]);
    assert!(view.automatic.recommended && view.builds[0].recommended);
    assert!(view.builds[1].released.is_none(), "not there yet");
    assert!(view.builds[2].withdrawn);
    *s.auto.lock().unwrap() = false;
    assert_eq!(s.builds.view(&game).unwrap().automatic.name, HEROIC);
}
