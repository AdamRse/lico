//! Tests of what a chosen program is, and of games added where they are.

use std::os::unix::fs::PermissionsExt;

use lico_core::model::{RunnerKind, SourceId};
use lico_core::services::{GameInstall, GameRepository, InstallRequest};

use super::*;
use crate::install::testing::program as windows;
use crate::install::tests::bench;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn tells_installers_from_games() {
    let tmp = tempfile::tempdir().unwrap();
    let mut inno = windows("");
    inno.extend(b"...<assemblyIdentity name=\"JR.Inno.Setup\"/>...");
    let mut nsis = windows("");
    nsis.extend(b"\xef\xbe\xad\xdeNullsoftInst");
    for (name, bytes, expected) in [
        ("quest.exe", inno.clone(), Some(Nature::Inno)),
        ("unins000.exe", inno, Some(Nature::Game)),
        ("alba.exe", nsis, Some(Nature::Nsis)),
        ("AlbaSetup.exe", windows(""), Some(Nature::Unknown)),
        ("alba2.exe", windows(""), Some(Nature::Game)),
        ("page.exe", b"<html>".to_vec(), None),
        ("a.msi", b"x".to_vec(), Some(Nature::Msi)),
        (
            "gog.sh",
            b"#!/bin/sh\n./startmojo mojosetup".to_vec(),
            Some(Nature::Mojo),
        ),
        (
            "start.sh",
            b"#!/bin/sh\n./game".to_vec(),
            Some(Nature::Game),
        ),
        ("game", b"\x7fELF".to_vec(), Some(Nature::Game)),
        ("libx.so.1", b"\x7fELF".to_vec(), None),
        ("notes.txt", b"hello".to_vec(), None),
    ] {
        let path = tmp.path().join(name);
        write(&path, &bytes);
        assert_eq!(nature(&path), expected, "{name}");
    }
}

#[test]
fn a_game_or_an_installer_is_guessed_and_both_are_offered() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("Alba/alba.exe");
    write(&game, &windows("Alba: A Game"));
    let games_dir = Path::new("/games");
    let found = find(&game, games_dir).unwrap();
    let kinds: Vec<_> = found.packages.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, [DownloadKind::Setup, DownloadKind::Program]);
    let chosen = &found.packages[found.selected];
    assert_eq!(
        (chosen.kind, chosen.title.as_str()),
        (DownloadKind::Program, "Alba: A Game")
    );
    assert_eq!(chosen.dir, tmp.path().join("Alba"));

    let setup = tmp.path().join("alba-setup.exe");
    write(&setup, &windows("Alba Setup"));
    let found = find(&setup, games_dir).unwrap();
    let chosen = &found.packages[found.selected];
    assert_eq!(
        (chosen.kind, chosen.title.as_str()),
        (DownloadKind::Setup, "Alba")
    );
    assert_eq!(chosen.dir, Path::new("/games/Alba"));

    // The uninstaller was chosen: the game is next to it.
    let wrong = tmp.path().join("Alba/unins000.exe");
    write(&wrong, &windows(""));
    let found = find(&wrong, games_dir).unwrap();
    assert!(found.redirected);
    assert_eq!(found.packages[0].installer, game);
}

#[test]
fn a_game_is_added_where_it_is() {
    let b = bench(Vec::new());
    let dir = b.tmp.path().join("mine/Quest");
    let program = dir.join("bin/quest.exe");
    write(&program, &windows("code name"));
    write(
        &dir.join("goggame-9.info"),
        br#"{"gameId":"9","rootGameId":"9","name":"The Quest","playTasks":
            [{"type":"FileTask","isPrimary":true,"path":"bin\\quest.exe","arguments":"-x"}]}"#,
    );
    let found = b.installer.find(&program).unwrap();
    let package = found.packages[found.selected].clone();
    assert_eq!((package.title.as_str(), &package.dir), ("The Quest", &dir));
    let request = InstallRequest {
        kind: package.kind,
        title: package.title,
        installer: package.installer,
        addons: Vec::new(),
        dir: package.dir,
        ..b.request()
    };
    assert!(matches!(b.install(request), InstallState::Done { .. }));
    assert_eq!(b.setup.count(), 0, "nothing run");
    let game = b.game("the-quest").unwrap();
    let native = NativeGame::from_game(&game);
    assert_eq!(native.command, program.to_string_lossy());
    assert_eq!(
        (native.args.as_str(), native.runner),
        ("-x", RunnerKind::Proton)
    );
    assert_eq!(game.attribute(attr::GOG_ID), Some("9"));
    assert_eq!(own_folder(&game), None, "never replaced");

    // A Linux game, without the right to be run.
    let linux = b.tmp.path().join("Alba-1.2.AppImage");
    write(&linux, b"\x7fELF");
    let package = b.installer.find(&linux).unwrap().packages.remove(0);
    let request = InstallRequest {
        kind: package.kind,
        title: package.title,
        installer: linux.clone(),
        dir: package.dir,
        addons: Vec::new(),
        ..b.request()
    };
    b.install(request);
    let game = b.game("alba").unwrap();
    assert_eq!(NativeGame::from_game(&game).runner, RunnerKind::Native);
    assert_eq!(
        fs::metadata(&linux).unwrap().permissions().mode() & 0o100,
        0o100
    );
    assert!(
        b.games
            .games()
            .unwrap()
            .iter()
            .all(|g| g.source == SourceId::NATIVE)
    );
}
