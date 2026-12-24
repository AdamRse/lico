//! Tests of the reading of a folder of downloads, with the names of real installers.

use super::*;
use crate::install::testing::{FakeArchives, program, slice};

const REANIMAL: [&str; 4] = [
    "setup_reanimal_2.0.1b_(96037)",
    "setup_reanimal_-_foxhead_and_muttonhead_masks_2.0.1b_(96037)",
    "setup_reanimal_red_flags_2.0.1b_(96037)",
    "setup_reanimal_-_the_prisoner_2.0.1b_(96037)",
];

fn find(chosen: &Path, games_dir: &Path) -> Result<Found, InstallProblem> {
    super::find(chosen, games_dir, &FakeArchives::default())
}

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
fn groups_addons_under_their_game() {
    let dir = folder(&REANIMAL);
    fs::write(dir.path().join("notes.txt"), "").unwrap();
    let games = find(dir.path(), Path::new("/games")).unwrap().packages;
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
        titles(&find(dir.path(), Path::new("/g")).unwrap().packages),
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
    let games = find(dir.path(), Path::new("/g")).unwrap().packages;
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
    let games = find(dir.path(), Path::new("/g")).unwrap().packages;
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

/// The download of REANIMAL as the user has it.
fn reanimal() -> tempfile::TempDir {
    let dir = folder(&REANIMAL);
    for n in 1..=4 {
        let part = dir.path().join(format!("{}-{n}.bin", REANIMAL[0]));
        fs::write(part, slice(40)).unwrap();
    }
    fs::write(dir.path().join("manual.pdf"), "").unwrap();
    fs::write(dir.path().join("reanimal.exe"), program("")).unwrap();
    dir
}

#[test]
fn any_file_of_the_download_leads_to_the_game() {
    let dir = reanimal();
    let start = dir.path().join(format!("{}.exe", REANIMAL[0]));
    let chosen = [
        (format!("{}.exe", REANIMAL[0]), false),
        (format!("{}.exe", REANIMAL[2]), true),
        (format!("{}-2.bin", REANIMAL[0]), true),
        ("manual.pdf".into(), true),
        ("reanimal.exe".into(), true),
    ];
    for (file, redirected) in chosen {
        let found = find(&dir.path().join(&file), Path::new("/g")).unwrap();
        assert_eq!(found.redirected, redirected, "{file}");
        let game = &found.packages[found.selected];
        assert_eq!(game.installer, start, "{file}");
        assert_eq!((game.addons.len(), game.files.len()), (3, 8));
        assert_eq!(game.version, "2.0.1b (96037)");
    }
}

#[test]
fn the_chosen_file_selects_its_game() {
    let dir = folder(&[
        "setup_a_1.0",
        "setup_b_1.0",
        "setup_b_dlc_1.0",
        "setup_b_2_1.0",
    ]);
    let selected = |file: &str| {
        let found = find(&dir.path().join(file), Path::new("/g")).unwrap();
        found.packages[found.selected].title.clone()
    };
    assert_eq!(selected("setup_a_1.0.exe"), "A");
    assert_eq!(selected("setup_b_dlc_1.0.exe"), "B");
    assert_eq!(selected("setup_b_2_1.0.exe"), "B 2");
}

#[test]
fn says_why_a_file_leads_nowhere() {
    let dir = folder(&["mygame"]);
    let find = |file: &str| {
        let path = dir.path().join(file);
        if !path.exists() {
            fs::write(&path, "x").unwrap();
        }
        super::find(&path, Path::new("/g"), &FakeArchives::default()).unwrap_err()
    };
    let program = dir.path().join("mygame.exe");
    assert_eq!(find("mygame.exe"), InstallProblem::NotInstaller(program));
    let unknown = InstallProblem::UnknownFile("notes.txt".into());
    assert_eq!(find("notes.txt"), unknown);
    let missing = InstallProblem::MissingPart("setup_x_1.0.exe".into());
    assert_eq!(find("setup_x_1.0-2.bin"), missing);

    // A game whose download was cut short is said at once; an add-on is only not saved.
    let dir = reanimal();
    let game = dir.path().join(format!("{}.exe", REANIMAL[0]));
    fs::write(dir.path().join(format!("{}.exe", REANIMAL[1])), "<html>").unwrap();
    let found = super::find(&game, Path::new("/g"), &FakeArchives::default()).unwrap();
    assert_eq!(found.packages[0].files.len(), 7);
    let part = dir.path().join(format!("{}-3.bin", REANIMAL[0]));
    fs::write(part, &slice(40)[..20]).unwrap();
    let cut = super::find(&game, Path::new("/g"), &FakeArchives::default());
    assert!(matches!(cut, Err(InstallProblem::BrokenPart(_))));
}

#[test]
fn an_archive_is_a_game_by_itself() {
    let dir = folder(&["setup_a_1.0"]);
    let file = dir.path().join("Hollow v1.5.zip");
    fs::write(&file, "zip").unwrap();
    let found = find(&file, Path::new("/g")).unwrap();
    let game = &found.packages[0];
    assert_eq!(
        (game.kind, found.redirected),
        (DownloadKind::Archive, false)
    );
    assert_eq!((game.version.as_str(), &game.files), ("1.5", &vec![file]));
    assert_eq!(game.title, "Hollow");
    assert_eq!(game.dir, PathBuf::from("/g/Hollow"));
    assert_eq!(
        without_version("Half-Life 2 - v1.1 beta", Some("1.1")),
        "Half-Life 2"
    );
    assert_eq!(without_version("Alba", None), "Alba");
}
