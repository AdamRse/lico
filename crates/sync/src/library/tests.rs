//! Tests of `LibrarySync` with a folder as the NAS: items listed here and there, sending,
//! dry runs, and a store-less game fetched on a new PC.

use std::fs;

use lico_core::model::{
    DetectedRunner, Direction, EmulatorProfile, Game, ItemKind, Place, ProfileCommand, RunnerKind,
    SourceId,
};
use lico_core::services::GameRepository;
use lico_core::testing::{MemoryProfiles, MemoryRepos};

use super::*;
use crate::{FolderRemote, SystemRunner};

fn profile(tmp: &Path) -> EmulatorProfile {
    EmulatorProfile {
        id: "snes".into(),
        name: "Snes9x".into(),
        platform: "Super Nintendo".into(),
        enabled: true,
        extensions: vec!["sfc".into()],
        roms_dir: Some(tmp.join("roms/snes").to_string_lossy().into_owned()),
        command: ProfileCommand {
            program: "snes9x".into(),
            args: vec!["{rom}".into()],
            ..ProfileCommand::default()
        },
        vars: Default::default(),
        save_paths: Vec::new(),
        bios_dir: Some("~/bios/snes".into()),
    }
}

/// A template for a console the PCs do not have.
fn templates() -> Vec<EmulatorProfile> {
    let mut ps2 = profile(Path::new("/unused"));
    ps2.id = "pcsx2".into();
    ps2.name = "PlayStation 2 (PCSX2)".into();
    ps2.platform = "PlayStation 2".into();
    ps2.roms_dir = Some("~/Roms/ps2".into());
    ps2.command.program = "pcsx2-qt".into();
    vec![ps2]
}

struct Pc {
    repos: Arc<MemoryRepos>,
    sync: LibrarySync,
}

fn pc(tmp: &Path, name: &str, nas: &Arc<FolderRemote>, profiles: Vec<EmulatorProfile>) -> Pc {
    let repos = Arc::new(MemoryRepos::default());
    let home = tmp.join(name).join("home");
    let sync = LibrarySync {
        remote: nas.clone(),
        root: "/shared".into(),
        games: repos.clone(),
        profiles: Arc::new(MemoryProfiles::with(profiles)),
        profiles_dir: home.join(".config/lico/emulators"),
        templates: templates(),
        apps_dir: home.join("apps"),
        installed: Arc::new(|p| p.id == "installed"),
        games_dir: home.join("Games"),
        windows_runner: Arc::new(|| {
            Some(DetectedRunner {
                kind: RunnerKind::Proton,
                name: "GE-Proton".into(),
                path: "/p/proton".into(),
            })
        }),
        runner: Arc::new(SystemRunner::default()),
        scratch: tmp.join(name).join("cache"),
        home: Some(home),
    };
    Pc { repos, sync }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn sends_everything_and_a_new_pc_gets_the_game_back() {
    let tmp = tempfile::tempdir().unwrap();
    let nas_dir = tmp.path().join("nas");
    fs::create_dir_all(&nas_dir).unwrap();
    // `root` is absolute: the folder remote joins it under its base like a NAS path.
    let nas = Arc::new(FolderRemote {
        base: nas_dir.clone(),
    });
    let a = pc(tmp.path(), "a", &nas, vec![profile(tmp.path())]);
    let game_dir = tmp.path().join("a/home/MyGames/hollow");
    write(&game_dir.join("run.sh"), "#!/bin/sh\n");
    write(&game_dir.join("data/level.pak"), "level");
    let mut game = Game::new(SourceId::NATIVE, "hollow", "Hollow Lantern");
    game.attributes.insert(
        "command".into(),
        game_dir.join("run.sh").to_string_lossy().into_owned(),
    );
    game.attributes
        .insert("working_dir".into(), "~/MyGames/hollow".into());
    a.repos.upsert_game(&game).unwrap();
    a.repos
        .upsert_game(&Game::new(SourceId::STEAM, "620", "Portal 2"))
        .unwrap();
    write(&tmp.path().join("roms/snes/mario.sfc"), "rom");
    write(&tmp.path().join("a/home/bios/snes/bios.bin"), "bios");
    write(
        &a.sync.profiles_dir.join("snes.toml"),
        "name = \"Snes9x\"\n",
    );

    let items = a.sync.items().unwrap();
    let kinds: Vec<(ItemKind, &str, bool)> = items
        .iter()
        .map(|i| (i.kind, i.name.as_str(), i.on_nas))
        .collect();
    assert_eq!(
        kinds,
        [
            (ItemKind::Game, "Hollow Lantern", false),
            (ItemKind::Roms, "Super Nintendo", false),
            (ItemKind::Bios, "Snes9x", false),
            (ItemKind::Profiles, "", false),
        ]
    );
    assert_eq!(items[0].local.as_deref(), Some(game_dir.as_path()));

    let dry = a
        .sync
        .transfer(
            &items[0],
            Direction::Send,
            TransferOptions { dry_run: true },
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(dry.report.files, 2);
    assert!(!nas_dir.join("shared/games").exists());
    for item in &items {
        a.sync
            .transfer(
                item,
                Direction::Send,
                TransferOptions::default(),
                &mut |_| {},
            )
            .unwrap();
    }
    assert!(nas_dir.join("shared/games/hollow/data/level.pak").is_file());
    assert!(
        nas_dir
            .join("shared/games/.lico-info/hollow.info")
            .is_file()
    );
    assert!(
        nas_dir
            .join("shared/roms/super-nintendo/mario.sfc")
            .is_file()
    );
    assert!(
        nas_dir
            .join("shared/emulators/bios/snes/bios.bin")
            .is_file()
    );
    assert!(
        nas_dir
            .join("shared/emulators/profiles/snes.toml")
            .is_file()
    );
    let sent = a.sync.items().unwrap();
    assert!(sent.iter().all(|i| i.place() == Place::Both), "{sent:?}");

    // A new PC with no games and no profiles yet.
    let b = pc(tmp.path(), "b", &nas, Vec::new());
    let items = b.sync.items().unwrap();
    let kinds: Vec<ItemKind> = items.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        [
            ItemKind::Game,
            ItemKind::Roms,
            ItemKind::Bios,
            ItemKind::Profiles
        ]
    );
    assert!(items.iter().all(|i| i.place() == Place::OnlyNas));
    let remote_game = &items[0];
    assert_eq!(remote_game.local, None);
    b.sync
        .transfer(
            remote_game,
            Direction::Fetch,
            TransferOptions::default(),
            &mut |_| {},
        )
        .unwrap();
    let fetched = b.repos.game(&game.id).unwrap().unwrap();
    let new_dir = tmp.path().join("b/home/Games/hollow");
    assert!(new_dir.join("data/level.pak").is_file());
    assert_eq!(
        fetched.attribute("command"),
        Some(new_dir.join("run.sh").to_string_lossy().as_ref())
    );
    b.sync
        .transfer(
            &items[3],
            Direction::Fetch,
            TransferOptions::default(),
            &mut |_| {},
        )
        .unwrap();
    assert!(b.sync.profiles_dir.join("snes.toml").is_file());
    let items = b.sync.items().unwrap();
    assert_eq!(items[0].local.as_deref(), Some(new_dir.as_path()));
}

/// A PC whose NAS is the folder `shared` of `tmp/nas`.
fn world(tmp: &Path, profiles: Vec<EmulatorProfile>) -> (Pc, PathBuf) {
    let base = tmp.join("nas");
    fs::create_dir_all(&base).unwrap();
    let nas = Arc::new(FolderRemote { base: base.clone() });
    (pc(tmp, "a", &nas, profiles), base.join("shared"))
}

impl Pc {
    fn item(&self, kind: ItemKind) -> LibraryItem {
        let items = self.sync.items().unwrap();
        let mut found = items.iter().filter(|i| i.kind == kind);
        let item = found.next().unwrap_or_else(|| panic!("{items:?}"));
        assert!(found.next().is_none(), "{items:?}");
        item.clone()
    }

    fn fetch(&self, kind: ItemKind) -> RemoteResult<Transferred> {
        let item = self.item(kind);
        let options = TransferOptions::default();
        self.sync
            .transfer(&item, Direction::Fetch, options, &mut |_| {})
    }
}

/// Sets the date of a file, in seconds before now.
fn aged(path: &Path, secs: u64) {
    let time = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// Puts an archive of `files` on the NAS; they and it are `secs` old.
fn archive(to: &Path, files: &[(&str, &str)], secs: u64) {
    let src = tempfile::tempdir().unwrap();
    for (path, text) in files {
        write(&src.path().join("Top").join(path), text);
        aged(&src.path().join("Top").join(path), secs);
    }
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    let tar = std::process::Command::new("tar")
        .arg("-czf")
        .arg(to)
        .arg("-C")
        .arg(src.path())
        .arg("Top")
        .status();
    assert!(tar.unwrap().success());
    aged(to, secs);
}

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
fn an_emulator_is_copied_and_given_to_the_profiles_needing_it() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let mut missing = templates().remove(0);
    missing.command.flatpak = Some("net.pcsx2.PCSX2".into());
    let mut installed = missing.clone();
    installed.id = "installed".into();
    let (a, nas) = world(
        tmp.path(),
        vec![missing, installed.clone(), profile(tmp.path())],
    );
    let file = nas.join("emulators/apps/pcsx2-v2.4-x64.AppImage");
    write(&file, "app");
    aged(&file, 5000);
    write(&nas.join("emulators/apps/readme.txt"), "not an emulator");

    a.fetch(ItemKind::App).unwrap();
    let program = a.sync.apps_dir.join("pcsx2-v2.4-x64.AppImage");
    let mode = fs::metadata(&program).unwrap().permissions().mode();
    assert_eq!(mode & 0o100, 0o100, "can be run");
    let profiles = a.sync.profiles.load().unwrap();
    let command = &profiles.get("pcsx2").unwrap().command;
    assert_eq!(Path::new(&command.program), program);
    assert_eq!(command.flatpak, None);
    assert_eq!(profiles.get("installed"), Some(&installed));
    assert_eq!(profiles.get("snes").unwrap().command.program, "snes9x");
    assert_eq!(app_program(&a.sync.apps_dir, &installed), Some(program));

    assert_eq!(a.item(ItemKind::App).place(), Place::Both);
    aged(&file, 100);
    assert_eq!(a.item(ItemKind::App).place(), Place::NasNewer);
}

#[test]
fn rom_folders_made_by_hand_are_recognised_and_compared() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, nas) = world(tmp.path(), vec![profile(tmp.path())]);
    write(&nas.join("roms/SNES/mario.sfc"), "rom");
    aged(&nas.join("roms/SNES/mario.sfc"), 5000);
    let snes = a.item(ItemKind::Roms);
    assert_eq!(
        (snes.name.as_str(), snes.place()),
        ("Super Nintendo", Place::OnlyNas)
    );
    assert!(!snes.no_emulator);
    a.fetch(ItemKind::Roms).unwrap();
    let here = tmp.path().join("roms/snes/mario.sfc");
    assert!(here.is_file(), "in the folder of the profile");
    write(&nas.join("roms/SNES/zelda.sfc"), "rom");
    assert_eq!(a.item(ItemKind::Roms).place(), Place::NasMore);
    aged(&nas.join("roms/SNES/mario.sfc"), 100);
    let snes = a.item(ItemKind::Roms);
    assert_eq!((snes.place(), snes.changes.nas_newer), (Place::NasNewer, 1));
    fs::remove_dir_all(nas.join("roms/SNES")).unwrap();

    // A console without emulator goes where its template will look.
    write(&nas.join("roms/ps2/game.iso"), "iso");
    let items = a.sync.items().unwrap();
    let ps2 = items.iter().find(|i| i.name == "PlayStation 2").unwrap();
    assert!(ps2.no_emulator);
    let options = TransferOptions::default();
    a.sync
        .transfer(ps2, Direction::Fetch, options, &mut |_| {})
        .unwrap();
    assert!(tmp.path().join("a/home/Roms/ps2/game.iso").is_file());
}

#[test]
fn preparing_creates_the_folders_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, nas) = world(tmp.path(), Vec::new());
    a.sync.prepare().unwrap();
    a.sync.prepare().unwrap();
    for dir in [
        "games",
        "installers",
        "roms",
        "emulators/apps",
        "emulators/bios",
    ] {
        assert_eq!(fs::read_dir(nas.join(dir)).unwrap().count(), 0, "{dir}");
    }
    assert!(a.sync.items().unwrap().is_empty());
}

#[test]
fn saved_installers_are_listed_and_fetched() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, nas) = world(tmp.path(), Vec::new());
    write(
        &nas.join("installers/quest/setup_quest_dlc_2.0_(20).exe"),
        "d",
    );
    write(&nas.join("installers/quest/setup_quest_2.0_(20).exe"), "g");
    write(&nas.join("installers/other/readme.txt"), "x");
    let item = a.item(ItemKind::Installer);
    assert_eq!(
        (item.name.as_str(), item.place()),
        ("Quest 2.0", Place::OnlyNas)
    );
    a.fetch(ItemKind::Installer).unwrap();
    let item = a.item(ItemKind::Installer);
    let here = a.sync.games_dir.join("installers/quest");
    assert_eq!(
        (item.place(), item.local),
        (Place::Both, Some(here.clone()))
    );
    assert!(here.join("setup_quest_2.0_(20).exe").is_file());
}
