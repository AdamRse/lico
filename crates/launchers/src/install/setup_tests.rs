//! Tests of installers with a window: the options they get, and where the game is found.

use std::fs;
use std::path::{Path, PathBuf};

use lico_core::model::twin::own_folder;
use lico_core::model::{NativeGame, RunnerKind};
use lico_core::services::{
    DownloadKind, GameRepository, InstallProblem, InstallRequest, InstallState,
};

use super::*;
use crate::install::testing::program;
use crate::install::tests::{Bench, bench};

fn request(b: &Bench, name: &str, mark: &str) -> InstallRequest {
    let installer = b.tmp.path().join("other").join(name);
    fs::create_dir_all(installer.parent().unwrap()).unwrap();
    let mut bytes = program("");
    bytes.extend(mark.as_bytes());
    fs::write(&installer, bytes).unwrap();
    InstallRequest {
        kind: DownloadKind::Setup,
        title: "Alba".into(),
        installer,
        addons: Vec::new(),
        dir: b.tmp.path().join("games/Alba"),
        ..b.request()
    }
}

/// The installer writes `file`.
fn writes(b: &Bench, file: PathBuf) {
    *b.setup.acts.lock().unwrap() = Some(Box::new(move |_| {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "MZ").unwrap();
    }));
}

#[test]
fn the_folder_offered_becomes_the_games() {
    let b = bench(Vec::new());
    let dir = b.tmp.path().join("games/Alba");
    writes(&b, dir.join("alba.exe"));
    let state = b.install(request(&b, "alba.exe", "Inno Setup"));
    let InstallState::Done { programs, .. } = state else {
        panic!("{state:?}");
    };
    assert_eq!(programs.unwrap().programs, [PathBuf::from("alba.exe")]);
    let spec = b.setup.specs.lock().unwrap()[0].clone();
    let option = format!("/DIR={}", windows_path(&dir));
    assert!(spec.args.contains(&option), "{:?}", spec.args);
    assert!(!spec.args.contains(&"/VERYSILENT".to_owned()));
    let game = b.game("alba").unwrap();
    assert_eq!(own_folder(&game), Some(dir.clone()));
    assert_eq!(NativeGame::from_game(&game).runner, RunnerKind::Proton);

    // Again: one game, new files.
    fs::write(dir.join("old"), "").unwrap();
    let state = b.install(request(&b, "alba.exe", "Inno Setup"));
    assert!(matches!(state, InstallState::Done { .. }));
    assert_eq!(b.games.games().unwrap().len(), 1);
    assert!(!dir.join("old").exists());
}

#[test]
fn a_game_put_among_the_windows_files_is_found() {
    let b = bench(Vec::new());
    let drive = b.tmp.path().join("prefixes/alba/pfx/drive_c");
    let folder = drive.join("Program Files (x86)/Studio Alba");
    writes(&b, folder.join("play.exe"));
    let state = b.install(request(&b, "setup.exe", ""));
    assert!(matches!(state, InstallState::Done { .. }), "{state:?}");
    let game = b.game("alba").unwrap();
    assert_eq!(game.install_dir, Some(folder.clone()));
    assert_eq!(own_folder(&game), None);
    // Again at the same place.
    let state = b.install(InstallRequest {
        replaces: Some(lico_core::services::Replaced {
            game: game.id,
            keep_saves: true,
        }),
        ..request(&b, "setup.exe", "")
    });
    assert!(matches!(state, InstallState::Done { .. }), "{state:?}");
    assert_eq!(b.game("alba").unwrap().install_dir, Some(folder));
}

#[test]
fn a_window_closed_too_soon_leaves_nothing() {
    let b = bench(Vec::new());
    *b.setup.acts.lock().unwrap() = Some(Box::new(|_| {}));
    let state = b.install(request(&b, "setup.exe", ""));
    assert_eq!(
        state,
        InstallState::Failed(InstallProblem::NothingInstalled)
    );
    assert!(b.games.games().unwrap().is_empty());
    assert!(!b.tmp.path().join("prefixes/alba").exists());
}

#[test]
fn gog_installers_for_linux_need_no_window() {
    let b = bench(Vec::new());
    let mut request = request(&b, "gog_alba.sh", "");
    fs::write(&request.installer, "#!/bin/sh\n# mojosetup\n").unwrap();
    let dir = request.dir.clone();
    writes(&b, dir.join("start.sh"));
    request.kind = DownloadKind::Setup;
    let state = b.install(request);
    assert!(matches!(state, InstallState::Done { .. }), "{state:?}");
    let spec = b.setup.specs.lock().unwrap()[0].clone();
    assert_eq!(spec.program, "sh");
    assert_eq!(spec.args.last().map(Path::new), Some(dir.as_path()));
    let native = NativeGame::from_game(&b.game("alba").unwrap());
    assert_eq!(native.runner, RunnerKind::Native);
    assert!(!b.tmp.path().join("prefixes/alba").exists());
}
