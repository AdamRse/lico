//! Tests of the reading of a folder of downloads, with the names of real installers.

use super::*;
use crate::install::testing::{program, slice};

const REANIMAL: [&str; 4] = [
    "setup_reanimal_2.0.1b_(96037)",
    "setup_reanimal_-_foxhead_and_muttonhead_masks_2.0.1b_(96037)",
    "setup_reanimal_red_flags_2.0.1b_(96037)",
    "setup_reanimal_-_the_prisoner_2.0.1b_(96037)",
];

fn folder(names: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in names {
        fs::write(dir.path().join(format!("{name}.exe")), program("")).unwrap();
    }
    dir
}

fn titles(games: &[Package]) -> Vec<(&str, Vec<&str>)> {
    games
        .iter()
        .map(|g| {
            let addons = g.addons.iter().map(|a| a.title.as_str()).collect();
            (g.title.as_str(), addons)
        })
        .collect()
}

#[test]
fn reads_installer_names() {
    let name = |stem| Name::parse(stem).unwrap();
    assert_eq!(name(REANIMAL[0]).words, ["reanimal"]);
    assert_eq!(name(REANIMAL[0]).build, 96037);
    assert_eq!(name("setup_fez_2.1.0.8").words, ["fez"]);
    assert_eq!(name("setup_portal_2_v1.4_(5)").words, ["portal", "2"]);
    assert_eq!(name("setup_1954_alcatraz_1.0").words, ["1954", "alcatraz"]);
    assert_eq!(name("setup_ufo_1.04_hotfix_2_(64bit)_(77)").words, ["ufo"]);
    assert!(name("setup_ufo_1.04_hotfix_2_(64bit)_(77)").bits64);
    assert_eq!(name("setup_arx_1.21_gog-3_(9)").words, ["arx"]);
    assert_eq!(Name::parse("patch_reanimal_1.0_to_2.0"), None);
    assert_eq!(Name::parse("setup_"), None);
}

#[test]
fn groups_addons_under_their_game() {
    let dir = folder(&REANIMAL);
    fs::write(dir.path().join("notes.txt"), "").unwrap();
    let games = find(dir.path(), Path::new("/games")).unwrap();
    assert_eq!(
        titles(&games),
        [(
            "Reanimal",
            vec![
                "Reanimal Red Flags",
                "Reanimal The Prisoner",
                "Reanimal Foxhead And Muttonhead Masks",
            ]
        )]
    );
    assert_eq!(games[0].dir, PathBuf::from("/games/Reanimal"));
}

#[test]
fn a_sequel_is_another_game() {
    let dir = folder(&[
        "setup_quest_1.0_(1)",
        "setup_quest_2_1.0_(2)",
        "setup_quest_2_the_isle_1.0_(3)",
        "setup_quest_iii_1.0_(4)",
    ]);
    assert_eq!(
        titles(&find(dir.path(), Path::new("/g")).unwrap()),
        [
            ("Quest", vec![]),
            ("Quest 2", vec!["Quest 2 The Isle"]),
            ("Quest Iii", vec![])
        ]
    );
}

#[test]
fn keeps_the_64_bit_then_the_newest_installer() {
    let dir = folder(&[
        "setup_quest_1.0_(64bit)_(8)",
        "setup_quest_1.1_(64bit)_(9)",
        "setup_quest_1.2_(10)",
    ]);
    let games = find(dir.path(), Path::new("/g")).unwrap();
    assert_eq!(games.len(), 1);
    assert!(
        games[0]
            .installer
            .ends_with("setup_quest_1.1_(64bit)_(9).exe")
    );
}

#[test]
fn prefers_the_title_written_in_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("setup_reanimal_2.0_(1).exe");
    fs::write(&file, program("What: a \"Game\"?   ")).unwrap();
    let games = find(dir.path(), Path::new("/g")).unwrap();
    assert_eq!(games[0].title, "What: a \"Game\"?");
    assert_eq!(games[0].dir, PathBuf::from("/g/What a Game"));
}

#[test]
fn says_when_there_is_nothing() {
    let dir = folder(&["reanimal"]);
    let games = Path::new("/g");
    assert_eq!(find(dir.path(), games), Err(InstallProblem::NoInstaller));
    let missing = find(&dir.path().join("no"), games);
    assert!(matches!(missing, Err(InstallProblem::Unreadable(_))));
}

#[test]
fn checks_that_the_download_is_whole() {
    let dir = folder(&["setup_a_1.0_(1)", "setup_a_b_1.0_(1)"]);
    let exe = dir.path().join("setup_a_1.0_(1).exe");
    let part = |n: u32| dir.path().join(format!("setup_a_1.0_(1)-{n}.bin"));
    let exe_size = fs::metadata(&exe).unwrap().len();
    assert_eq!(check_parts(&exe), Ok(exe_size));

    fs::write(part(1), slice(100)).unwrap();
    fs::write(part(3), slice(50)).unwrap();
    let file = |n: u32| format!("setup_a_1.0_(1)-{n}.bin");
    assert_eq!(check_parts(&exe), Err(InstallProblem::MissingPart(file(2))));
    fs::write(part(2), &slice(100)[..60]).unwrap();
    assert_eq!(check_parts(&exe), Err(InstallProblem::BrokenPart(file(2))));
    fs::write(part(2), slice(100)).unwrap();
    assert_eq!(check_parts(&exe), Ok(exe_size + 250));

    fs::write(&exe, "<html>").unwrap();
    let exe_name = "setup_a_1.0_(1).exe".to_owned();
    assert_eq!(check_parts(&exe), Err(InstallProblem::BrokenPart(exe_name)));
}
