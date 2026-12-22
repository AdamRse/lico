//! Tests of `LibrarySync` with a folder as the NAS: items listed here and there, sending,
//! dry runs, and a store-less game fetched on a new PC.

use std::fs;

use lico_core::model::{Direction, EmulatorProfile, Game, ItemKind, ProfileCommand, SourceId};
use lico_core::services::GameRepository;
use lico_core::testing::{MemoryProfiles, MemoryRepos};

use super::*;
use crate::FolderRemote;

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
        games_dir: home.join("Games"),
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
            (ItemKind::Profiles, "", false),
            (ItemKind::Bios, "Snes9x", false),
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
    assert_eq!(dry.files, 2);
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
    assert!(a.sync.items().unwrap().iter().all(|i| i.on_nas));

    // A new PC with no games and no profiles yet.
    let b = pc(tmp.path(), "b", &nas, Vec::new());
    let items = b.sync.items().unwrap();
    assert_eq!(
        items.len(),
        2,
        "the NAS game and the profiles folder: {items:?}"
    );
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
            &items[1],
            Direction::Fetch,
            TransferOptions::default(),
            &mut |_| {},
        )
        .unwrap();
    assert!(b.sync.profiles_dir.join("snes.toml").is_file());
    let items = b.sync.items().unwrap();
    assert_eq!(items[0].local.as_deref(), Some(new_dir.as_path()));
}
