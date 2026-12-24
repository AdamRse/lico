//! Tests of games kept as archives: installed from the NAS or from this PC, then updated.

use lico_core::services::{ArchiveGame, ArchiveTools};

use super::*;

#[test]
fn an_archive_is_installed_then_updated_when_the_nas_has_a_newer_one() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, nas) = world(tmp.path(), Vec::new());
    let file = nas.join("games/Hollow_Lantern.tar.gz");
    let v1 = [
        ("Hollow.exe", "v1"),
        ("setup.exe", "x"),
        ("save.dat", "new"),
    ];
    archive(&file, &v1, 5000);

    let item = a.item(ItemKind::Archive);
    assert_eq!(
        (item.name.as_str(), item.place()),
        ("Hollow Lantern", Place::OnlyNas)
    );
    let preview = TransferOptions { dry_run: true };
    let done = a
        .sync
        .transfer(&item, Direction::Fetch, preview, &mut |_| {})
        .unwrap();
    assert_eq!((done.report.files, done.installed), (1, None));
    assert!(!a.sync.games_dir.exists());

    let installed = a.fetch(ItemKind::Archive).unwrap().installed.unwrap();
    assert_eq!(installed.programs, [Path::new("Hollow.exe")]);
    let folder = a.sync.games_dir.join("hollow-lantern");
    let game = a.repos.game(&installed.game).unwrap().unwrap();
    let native = NativeGame::from_game(&game);
    assert_eq!(Path::new(&native.command), folder.join("Hollow.exe"));
    assert_eq!(native.runner, RunnerKind::Proton);
    let left: Vec<_> = fs::read_dir(&a.sync.games_dir).unwrap().flatten().collect();
    assert_eq!(left.len(), 1, "no download left: {left:?}");
    assert_eq!(a.item(ItemKind::Archive).place(), Place::Both);
    let again = a.fetch(ItemKind::Archive).unwrap();
    assert_eq!(again.report.files, 0);

    // The user played, then a newer archive came.
    write(&folder.join("save.dat"), "mine");
    let v2 = [
        ("Hollow.exe", "v2"),
        ("Hollow2.exe", "b"),
        ("save.dat", "new"),
    ];
    archive(&file, &v2, 1000);
    let item = a.item(ItemKind::Archive);
    assert_eq!(item.place(), Place::NasNewer);
    assert_eq!(item.local.as_deref(), Some(folder.as_path()));
    a.fetch(ItemKind::Archive).unwrap();
    let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    assert_eq!(
        (read("Hollow.exe"), read("save.dat")),
        ("v2".into(), "mine".into())
    );
    assert_eq!(a.repos.games().unwrap().len(), 1);
    assert_eq!(a.item(ItemKind::Archive).place(), Place::Both);
}

#[test]
fn an_archive_with_nothing_to_start_says_where_it_is() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, nas) = world(tmp.path(), Vec::new());
    archive(&nas.join("games/Photos.tar.gz"), &[("a.txt", "a")], 10);
    let err = a.fetch(ItemKind::Archive).unwrap_err();
    assert_eq!(err.problem, RemoteProblem::NoProgram);
    assert!(err.detail.ends_with("Games/photos"), "{err}");
}

#[test]
fn an_archive_with_another_name_updates_the_game_of_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _) = world(tmp.path(), Vec::new());
    let tools = ArchiveInstaller {
        games: a.repos.clone(),
        runner: Arc::new(SystemRunner::default()),
    };
    let folder = tmp.path().join("Hollow");
    for (name, text) in [("Hollow-v1.5.7z", "v1"), ("Hollow-v1.6.7z", "v2")] {
        let (content, archive) = (tmp.path().join("new"), tmp.path().join(name));
        write(&archive, text);
        write(&content.join("run.sh"), text);
        aged(
            &content.join("run.sh"),
            if text == "v1" { 900 } else { 100 },
        );
        let new = ArchiveGame {
            content: &content,
            archive: &archive,
            title: "Hollow",
            folder: &folder,
            runner: None,
            game: None,
        };
        tools.add(&new).unwrap();
    }
    let games = a.repos.games().unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].attribute("nas_archive"), Some("Hollow-v1.6.7z"));
    assert_eq!(fs::read_to_string(folder.join("run.sh")).unwrap(), "v2");
}
