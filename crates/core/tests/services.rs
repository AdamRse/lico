//! Integration tests of the service traits through the `testing` mocks: registry wiring,
//! launching, metadata chain, save resolution, play sessions, remote storage, session switching.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use lico_core::CoreError;
use lico_core::model::{
    ArtworkKind, CommandTemplate, Game, Metadata, Mode, PlaySession, SaveLocation, SaveOrigin,
    SourceId,
};
use lico_core::services::{
    Clock, Launcher, LibraryScanner, MetadataSource, ProcessRunner, Registry, RemoteStorage,
    SaveLocator, SessionBackend, fetch_metadata, locate_saves,
};
use lico_core::testing::{
    FakeLauncher, FakeSession, FixedClock, MemoryRemote, RecordingRunner, StaticMetadata,
    StaticSaveLocator, StaticScanner, Transfer,
};

fn steam_launcher(runner: Arc<RecordingRunner>) -> FakeLauncher {
    FakeLauncher {
        source: SourceId::STEAM,
        template: CommandTemplate {
            program: "steam".into(),
            args: vec!["-silent".into(), "steam://rungameid/{external_id}".into()],
            ..CommandTemplate::default()
        },
        runner,
    }
}

#[test]
fn scanned_game_is_launched_through_registry() {
    let runner = Arc::new(RecordingRunner::default());
    let mut launchers: Registry<dyn Launcher> = Registry::new();
    launchers
        .register(Arc::new(steam_launcher(runner.clone())))
        .unwrap();
    let mut scanners: Registry<dyn LibraryScanner> = Registry::new();
    let portal = Game::new(SourceId::STEAM, "620", "Portal 2");
    scanners
        .register(Arc::new(StaticScanner {
            source: SourceId::STEAM,
            games: vec![portal],
        }))
        .unwrap();

    let games: Vec<Game> = scanners.iter().flat_map(|s| s.scan().unwrap()).collect();
    let game = &games[0];
    let mut process = launchers.get(&game.source).unwrap().launch(game).unwrap();

    assert!(process.wait().unwrap().success());
    let spawned = runner.spawned();
    assert_eq!(spawned[0].program, "steam");
    assert_eq!(spawned[0].args, vec!["-silent", "steam://rungameid/620"]);
}

#[test]
fn launcher_rejects_other_sources_and_bad_templates() {
    let runner = Arc::new(RecordingRunner::default());
    let launcher = steam_launcher(runner.clone());
    let heroic = Game::new(SourceId::HEROIC, "Fortnite", "Fortnite");
    assert!(matches!(
        launcher.launch(&heroic),
        Err(CoreError::Unsupported { .. })
    ));

    let mut broken = steam_launcher(runner.clone());
    broken.template.args = vec!["{missing}".into()];
    let game = Game::new(SourceId::STEAM, "620", "Portal 2");
    assert!(matches!(broken.launch(&game), Err(CoreError::Template(_))));
    assert!(runner.spawned().is_empty());
}

#[test]
fn killed_process_has_no_exit_code() {
    let runner = RecordingRunner::exiting(3);
    let mut p = runner
        .spawn(&lico_core::model::LaunchSpec::new("x"))
        .unwrap();
    assert_eq!(p.wait().unwrap().code, Some(3));
    p.control().kill().unwrap();
    assert_eq!(p.wait().unwrap().code, None);
}

#[test]
fn metadata_chain_skips_failures_and_respects_priority() {
    let game = Game::new(SourceId::STEAM, "620", "Portal 2");
    let user = StaticMetadata {
        name: "override".into(),
        entries: [(
            game.id.clone(),
            Metadata {
                title: Some("Portal Deux".into()),
                ..Metadata::default()
            },
        )]
        .into(),
        fail: false,
    };
    let broken = StaticMetadata {
        name: "broken".into(),
        fail: true,
        ..StaticMetadata::default()
    };
    let remote = StaticMetadata {
        name: "steamgriddb".into(),
        entries: [(
            game.id.clone(),
            Metadata {
                title: Some("Portal 2".into()),
                artwork: vec![lico_core::model::Artwork {
                    kind: ArtworkKind::Cover,
                    location: "https://c".into(),
                }],
                ..Metadata::default()
            },
        )]
        .into(),
        fail: false,
    };
    let chain: [&dyn MetadataSource; 3] = [&user, &broken, &remote];
    let meta = fetch_metadata(&chain, &game);
    assert_eq!(meta.title.as_deref(), Some("Portal Deux"));
    assert_eq!(meta.artwork(ArtworkKind::Cover), Some("https://c"));
}

#[test]
fn save_locators_apply_manual_wins() {
    let game = Game::new(SourceId::NATIVE, "celeste", "Celeste");
    let loc = |p: &str, origin| SaveLocation {
        path: p.into(),
        origin,
    };
    let manifest = StaticSaveLocator {
        name: "ludusavi".into(),
        locations: vec![loc("/auto", SaveOrigin::Manifest)],
        fail: false,
    };
    let broken = StaticSaveLocator {
        name: "broken".into(),
        fail: true,
        ..StaticSaveLocator::default()
    };
    let manual = StaticSaveLocator {
        name: "manual".into(),
        locations: vec![loc("/mine", SaveOrigin::Manual)],
        fail: false,
    };
    let only_auto: [&dyn SaveLocator; 2] = [&manifest, &broken];
    assert_eq!(
        locate_saves(&only_auto, &game),
        vec![loc("/auto", SaveOrigin::Manifest)]
    );
    let all: [&dyn SaveLocator; 3] = [&manifest, &broken, &manual];
    assert_eq!(
        locate_saves(&all, &game),
        vec![loc("/mine", SaveOrigin::Manual)]
    );
}

#[test]
fn play_session_measured_with_clock() {
    let clock = FixedClock::at(1_000);
    let mut session = PlaySession::start(Game::new(SourceId::STEAM, "620", "P").id, clock.now());
    clock.advance(Duration::from_secs(90));
    session.finish(clock.now());
    assert_eq!(session.duration(clock.now()), Duration::from_secs(90));
}

#[test]
fn remote_storage_records_transfers_and_fails_offline() {
    let remote = MemoryRemote::online(42);
    let report = remote
        .push(Path::new("/saves/celeste"), Path::new("saves/celeste"))
        .unwrap();
    assert_eq!((report.files, report.bytes), (1, 42));
    assert_eq!(
        remote.transfers(),
        vec![Transfer::Push {
            local: "/saves/celeste".into(),
            remote: "saves/celeste".into()
        }]
    );
    let offline = MemoryRemote::default();
    assert!(!offline.is_reachable());
    assert!(offline.pull(Path::new("a"), Path::new("/b")).is_err());
}

#[test]
fn session_backend_switches_mode() {
    let session = FakeSession::new(Mode::Desktop);
    assert!(session.is_available());
    session.switch_to(Mode::Console).unwrap();
    assert_eq!(session.current_mode().unwrap(), Mode::Console);
    assert_eq!(session.switches(), vec![Mode::Console]);
}

#[test]
fn memory_repositories_follow_the_contract() {
    use lico_core::services::{GameRepository, PlayHistory};
    use lico_core::testing::MemoryRepos;
    use std::time::SystemTime;

    let repos = MemoryRepos::default();
    let game = Game::new(SourceId::STEAM, "620", "portal 2");
    repos.upsert_game(&game).unwrap();
    repos
        .upsert_game(&Game::new(SourceId::STEAM, "1", "Antichamber"))
        .unwrap();
    let titles: Vec<_> = repos
        .games()
        .unwrap()
        .into_iter()
        .map(|g| g.title)
        .collect();
    assert_eq!(titles, vec!["Antichamber", "portal 2"]);

    let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
    let mut session = PlaySession::start(game.id.clone(), t0);
    repos.record_session(&session).unwrap();
    session.finish(t0 + Duration::from_secs(90));
    repos.record_session(&session).unwrap();
    let stats = repos.play_stats(&game.id).unwrap();
    assert_eq!((stats.sessions, stats.total), (1, Duration::from_secs(90)));

    assert!(repos.delete_game(&game.id).unwrap());
    assert!(!repos.delete_game(&game.id).unwrap());
}
