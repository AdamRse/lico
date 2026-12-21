//! Integration tests of the SQLite database: opening a file, and CRUD of every repository.
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use lico_core::model::{
    Artwork, ArtworkKind, Game, LabelKind, PlaySession, SaveOrigin, SaveRule, SaveVersion,
    SmartFilter, SortOrder, SourceId, Tag, VersionReason,
};
use lico_core::services::{
    ArtworkRepository, FilterRepository, GameRepository, MetadataSource, PlayHistory, SaveLocator,
    SaveRepository, SaveVersions,
};
use storage::Database;
use storage::db::SCHEMA_VERSION;

fn db() -> Database {
    Database::open_in_memory().unwrap()
}

fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

fn portal() -> Game {
    let mut g = Game::new(SourceId::STEAM, "620", "Portal 2");
    g.install_dir = Some("/games/Portal 2".into());
    g.attributes.insert("proton".into(), "false".into());
    g.labels.set_auto(["Puzzle", "Coop"]);
    g.labels.add_manual("Favourite");
    g.labels.remove("Coop"); // auto label removed by the user: suppressed
    g
}

#[test]
fn file_database_uses_wal_and_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("data/lico.db");
    {
        let db = Database::open(&file).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        db.upsert_game(&portal()).unwrap();
    }
    let db = Database::open(&file).unwrap();
    assert_eq!(db.games().unwrap().len(), 1);
    assert!(dir.path().join("data/lico.db-wal").exists());
    // Already up to date: no backup written.
    assert!(!storage::db::backup_path(&file, SCHEMA_VERSION).exists());
}

#[test]
fn game_round_trip_keeps_labels_suppressions_and_attributes() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    let back = db.game(&game.id).unwrap().unwrap();
    assert!(back.added_at.is_some());
    assert_eq!(
        Game {
            added_at: None,
            ..back.clone()
        },
        game
    );
    let kinds: Vec<_> = back
        .labels
        .iter()
        .map(|l| (l.name.as_str(), l.kind))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("Favourite", LabelKind::Manual),
            ("Puzzle", LabelKind::Auto)
        ]
    );
    assert_eq!(back.labels.suppressed().collect::<Vec<_>>(), vec!["coop"]);
}

#[test]
fn upsert_replaces_and_games_are_sorted() {
    let db = db();
    let mut game = portal();
    db.upsert_game(&game).unwrap();
    game.title = "Portal 2 (GOTY)".into();
    game.installed = false;
    game.attributes.clear();
    game.labels.set_auto(["Puzzle", "Sci-fi"]);
    db.upsert_game(&game).unwrap();
    db.upsert_game(&Game::new(SourceId::EPIC, "fn", "alan wake"))
        .unwrap();

    let all = db.games().unwrap();
    let titles: Vec<_> = all.iter().map(|g| g.title.as_str()).collect();
    assert_eq!(titles, vec!["alan wake", "Portal 2 (GOTY)"]);
    let added = all[1].added_at;
    assert_eq!(
        all[1],
        Game {
            added_at: added,
            ..game
        }
    );
}

#[test]
fn delete_cascades_and_unused_labels_are_pruned() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    db.record_session(&PlaySession::start(game.id.clone(), at(10)))
        .unwrap();
    db.set_manual_saves(&game.id, &[PathBuf::from("/s")])
        .unwrap();
    assert!(db.delete_game(&game.id).unwrap());
    assert!(!db.delete_game(&game.id).unwrap());
    assert_eq!(db.game(&game.id).unwrap(), None);
    assert!(db.sessions(&game.id).unwrap().is_empty());
    assert!(db.manual_saves(&game.id).unwrap().is_empty());
    assert_eq!(db.prune_labels().unwrap(), 3);
}

#[test]
fn play_sessions_update_end_and_give_stats() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    let mut first = PlaySession::start(game.id.clone(), at(100));
    db.record_session(&first).unwrap();
    first.finish(at(160));
    db.record_session(&first).unwrap();
    let running = PlaySession::start(game.id.clone(), at(500));
    db.record_session(&running).unwrap();

    assert_eq!(db.sessions(&game.id).unwrap(), vec![first, running]);
    let stats = db.play_stats(&game.id).unwrap();
    assert_eq!(stats.sessions, 2);
    assert_eq!(stats.total, Duration::from_secs(60));
    assert_eq!(stats.last_played, Some(at(500)));
    let all = db.all_play_stats().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[&game.id], stats);
}

#[test]
fn added_time_is_kept_on_update() {
    let db = db();
    let mut game = portal();
    db.upsert_game(&game).unwrap();
    let first = db.game(&game.id).unwrap().unwrap().added_at;
    std::thread::sleep(Duration::from_millis(5));
    game.title = "Renamed".into();
    db.upsert_game(&game).unwrap();
    assert_eq!(db.game(&game.id).unwrap().unwrap().added_at, first);
}

#[test]
fn smart_filters_and_sort_order_round_trip() {
    let db = db();
    assert!(db.smart_filters().unwrap().is_empty());
    assert_eq!(db.sort_order().unwrap(), SortOrder::Name);
    let filters = vec![
        SmartFilter {
            name: "Coop à finir".into(),
            include: vec![Tag::label("Coop"), Tag::Source(SourceId::STEAM)],
            exclude: vec![Tag::label("Terminé"), Tag::NeverPlayed],
            sort: Some(SortOrder::LastPlayed),
        },
        SmartFilter {
            name: "Récents".into(),
            include: vec![Tag::RecentlyPlayed],
            ..SmartFilter::default()
        },
    ];
    db.set_smart_filters(&filters).unwrap();
    assert_eq!(db.smart_filters().unwrap(), filters);
    db.set_smart_filters(&filters[1..]).unwrap();
    assert_eq!(db.smart_filters().unwrap(), filters[1..]);
    db.set_sort_order(SortOrder::PlayTime).unwrap();
    assert_eq!(db.sort_order().unwrap(), SortOrder::PlayTime);
}

#[test]
fn session_of_unknown_game_is_rejected() {
    let db = db();
    let ghost = PlaySession::start(portal().id, at(1));
    assert!(db.record_session(&ghost).is_err());
}

#[test]
fn manual_saves_keep_order_and_feed_the_locator() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    let paths = [PathBuf::from("/b"), PathBuf::from("/a")];
    db.set_manual_saves(&game.id, &paths).unwrap();
    assert_eq!(db.manual_saves(&game.id).unwrap(), paths);
    let located = db.locate(&game).unwrap();
    assert_eq!(located.len(), 2);
    assert!(located.iter().all(|l| l.origin == SaveOrigin::Manual));
    db.set_manual_saves(&game.id, &[]).unwrap();
    assert!(db.locate(&game).unwrap().is_empty());
}

#[test]
fn manifest_rules_are_replaced_and_versioned() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    assert!(db.manifest_rules(&game.id).unwrap().is_empty());
    assert!(db.manifest_versions().unwrap().is_empty());
    let rule = SaveRule::from_line("<base>/save\tsave\twindows/steam").unwrap();
    db.set_manifest_rules(&game.id, "v1", std::slice::from_ref(&rule))
        .unwrap();
    assert_eq!(db.manifest_rules(&game.id).unwrap(), vec![rule]);
    // Not in the manifest: remembered with no rules.
    db.set_manifest_rules(&game.id, "v2", &[]).unwrap();
    assert!(db.manifest_rules(&game.id).unwrap().is_empty());
    assert_eq!(db.manifest_versions().unwrap()[&game.id], "v2");
}

#[test]
fn save_versions_newest_first_and_deleted() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    let version = |secs, reason| SaveVersion {
        id: 0,
        game: game.id.clone(),
        created_at: at(secs),
        reason,
        file: format!("{secs}.tar.gz"),
        size: 42,
        fingerprint: "f".into(),
        locations: vec![PathBuf::from("/a"), PathBuf::from("/b c")],
    };
    let old = db
        .add_version(&version(10, VersionReason::BeforeGame))
        .unwrap();
    let new = db
        .add_version(&version(20, VersionReason::AfterGame))
        .unwrap();
    let all = db.versions(&game.id).unwrap();
    assert_eq!(all.iter().map(|v| v.id).collect::<Vec<_>>(), [new, old]);
    assert_eq!(all[0].reason, VersionReason::AfterGame);
    assert_eq!(
        all[0].locations,
        version(20, VersionReason::AfterGame).locations
    );
    assert_eq!(all[0].created_at, at(20));
    db.delete_version(old).unwrap();
    assert_eq!(db.versions(&game.id).unwrap().len(), 1);
}

#[test]
fn artwork_overrides_replace_clear_and_feed_metadata() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    assert_eq!(db.fetch(&game).unwrap(), None);
    let art = |kind, location: &str| Artwork {
        kind,
        location: location.into(),
    };
    db.set_artwork_override(&game.id, &art(ArtworkKind::Logo, "/l.png"))
        .unwrap();
    db.set_artwork_override(&game.id, &art(ArtworkKind::Cover, "/old.png"))
        .unwrap();
    db.set_artwork_override(&game.id, &art(ArtworkKind::Cover, "/c.png"))
        .unwrap();
    assert_eq!(
        db.artwork_overrides(&game.id).unwrap(),
        vec![
            art(ArtworkKind::Cover, "/c.png"),
            art(ArtworkKind::Logo, "/l.png")
        ]
    );
    let meta = db.fetch(&game).unwrap().unwrap();
    assert_eq!(meta.artwork(ArtworkKind::Cover), Some("/c.png"));
    assert!(
        db.clear_artwork_override(&game.id, ArtworkKind::Cover)
            .unwrap()
    );
    assert!(
        !db.clear_artwork_override(&game.id, ArtworkKind::Cover)
            .unwrap()
    );
}

#[test]
fn settings_and_scan_times() {
    let db = db();
    assert_eq!(db.setting("sort").unwrap(), None);
    db.set_setting("sort", "title").unwrap();
    db.set_setting("sort", "last_played").unwrap();
    assert_eq!(db.setting("sort").unwrap().as_deref(), Some("last_played"));

    assert_eq!(db.last_scan(&SourceId::STEAM).unwrap(), None);
    db.record_scan(&SourceId::STEAM, at(42)).unwrap();
    assert_eq!(db.last_scan(&SourceId::STEAM).unwrap(), Some(at(42)));
}

#[test]
fn database_is_shareable_across_threads() {
    let db = std::sync::Arc::new(db());
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let db = db.clone();
            std::thread::spawn(move || {
                db.upsert_game(&Game::new(
                    SourceId::NATIVE,
                    i.to_string(),
                    format!("Game {i}"),
                ))
                .unwrap();
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(db.games().unwrap().len(), 4);
}

#[test]
fn fetched_artwork_is_replaced_and_separate_from_overrides() {
    let db = db();
    let game = portal();
    db.upsert_game(&game).unwrap();
    let art = |kind, location: &str| Artwork {
        kind,
        location: location.into(),
    };
    db.set_artwork_override(&game.id, &art(ArtworkKind::Cover, "/mine.png"))
        .unwrap();
    db.set_fetched_artwork(
        &game.id,
        &[
            art(ArtworkKind::Hero, "https://x/h.jpg"),
            art(ArtworkKind::Cover, "https://x/c.jpg"),
        ],
    )
    .unwrap();
    assert_eq!(
        db.fetched_artwork(&game.id).unwrap(),
        vec![
            art(ArtworkKind::Cover, "https://x/c.jpg"),
            art(ArtworkKind::Hero, "https://x/h.jpg")
        ]
    );
    db.set_fetched_artwork(&game.id, &[art(ArtworkKind::Logo, "https://x/l.png")])
        .unwrap();
    assert_eq!(
        db.fetched_artwork(&game.id).unwrap(),
        vec![art(ArtworkKind::Logo, "https://x/l.png")]
    );
    assert_eq!(db.artwork_overrides(&game.id).unwrap().len(), 1);
}
