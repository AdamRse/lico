//! Tests of `Resolver` and the worker: chain priority, online lookups only when useful,
//! failures retried, no keys = local only.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use lico_core::CoreError;
use lico_core::model::{Artwork, SourceId};
use lico_core::testing::{FixedClock, MemoryRepos, StaticMetadata};

use super::*;
use crate::cache::{DisplaySizes, png};
use crate::testing::FakeHttp;

/// Source counting its calls, optionally failing.
struct Counting {
    inner: StaticMetadata,
    calls: AtomicUsize,
    fail: Mutex<bool>,
}

impl Counting {
    fn new(name: &str, game: &Game, meta: Metadata) -> Arc<Self> {
        Arc::new(Self {
            inner: StaticMetadata {
                name: name.into(),
                entries: [(game.id.clone(), meta)].into(),
                fail: false,
            },
            calls: AtomicUsize::new(0),
            fail: Mutex::new(false),
        })
    }
}

impl MetadataSource for Counting {
    fn name(&self) -> &str {
        &self.inner.name
    }
    fn fetch(&self, game: &Game) -> lico_core::CoreResult<Option<Metadata>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if *self.fail.lock().unwrap() {
            return Err(CoreError::backend("offline", "mock"));
        }
        self.inner.fetch(game)
    }
}

fn art(kind: ArtworkKind, location: &str) -> Metadata {
    Metadata {
        artwork: vec![Artwork {
            kind,
            location: location.into(),
        }],
        ..Metadata::default()
    }
}

fn image(dir: &Path, name: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, png(8, 12)).unwrap();
    path.to_string_lossy().into_owned()
}

struct Setup {
    repos: Arc<MemoryRepos>,
    clock: Arc<FixedClock>,
    http: Arc<FakeHttp>,
    game: Game,
}

fn setup(_tmp: &Path) -> Setup {
    let repos = Arc::new(MemoryRepos::default());
    let game = Game::new(SourceId::EPIC, "hades", "Hades");
    repos.upsert_game(&game).unwrap();
    Setup {
        repos,
        clock: Arc::new(FixedClock::at(1_000_000)),
        http: Arc::new(FakeHttp::default()),
        game,
    }
}

impl Setup {
    fn resolver(
        &self,
        tmp: &Path,
        local: Vec<Arc<dyn MetadataSource>>,
        online: Vec<OnlineSource>,
    ) -> Resolver {
        Resolver {
            local,
            online,
            games: self.repos.clone(),
            artwork: self.repos.clone(),
            cache: ImageCache {
                dir: tmp.join("cache"),
                http: self.http.clone(),
                sizes: DisplaySizes::default(),
            },
            clock: self.clock.clone(),
            retry_after: Duration::from_secs(30 * 86_400),
        }
    }
}

const ART: Provides = Provides {
    artwork: true,
    info: false,
};
const ALL: Provides = Provides {
    artwork: true,
    info: true,
};

#[test]
fn user_override_wins_and_online_only_fills_gaps() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path());
    let mine = image(tmp.path(), "mine.png");
    let theirs = image(tmp.path(), "theirs.png");
    let user = Counting::new("user", &s.game, art(ArtworkKind::Cover, &mine));
    let local = Counting::new("heroic", &s.game, art(ArtworkKind::Cover, &theirs));
    s.http.answer("https://sgdb/hero.png", 200, png(30, 10));
    let mut online = art(ArtworkKind::Hero, "https://sgdb/hero.png");
    online.artwork.push(Artwork {
        kind: ArtworkKind::Cover,
        location: "https://sgdb/cover.png".into(),
    });
    online.genres = vec!["Roguelike".into()];
    let sgdb = Counting::new("sgdb", &s.game, online);
    let resolver = s.resolver(
        tmp.path(),
        vec![user.clone(), local],
        vec![OnlineSource {
            source: sgdb.clone(),
            provides: ALL,
            storeless_only: false,
        }],
    );

    let (known, skipped) = resolver.known(&s.game, false);
    assert!(known.cover.is_some() && known.hero.is_none() && !skipped);
    assert!(resolver.needs_lookup(&s.game));

    let found = resolver.lookup(&s.game);
    assert!(found.game_changed);
    assert!(found.hero.is_some());
    // The cover is still the user's: same cached file as before.
    assert_eq!(found.cover, known.cover);
    let game = s.repos.game(&s.game.id).unwrap().unwrap();
    assert!(game.labels.contains("Roguelike"));
    assert_eq!(s.repos.fetched_artwork(&s.game.id).unwrap().len(), 2);

    // Looked up: not asked again before `retry_after`, remembered artwork used.
    assert!(!resolver.needs_lookup(&game));
    let (again, _) = resolver.known(&game, false);
    assert_eq!(again.hero, found.hero);
    assert_eq!(sgdb.calls.load(Ordering::SeqCst), 1);
    s.clock.advance(Duration::from_secs(31 * 86_400));
    // Still missing nothing shown, but genres are known and artwork too: nothing to ask.
    assert!(!resolver.needs_lookup(&game));
}

#[test]
fn artwork_only_sources_are_skipped_when_artwork_is_known() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path());
    let cover = image(tmp.path(), "c.png");
    let hero = image(tmp.path(), "h.png");
    let mut both = art(ArtworkKind::Cover, &cover);
    both.fill_from(art(ArtworkKind::Hero, &hero));
    let local = Counting::new("steam", &s.game, both);
    let sgdb = Counting::new("sgdb", &s.game, Metadata::default());
    let resolver = s.resolver(
        tmp.path(),
        vec![local],
        vec![OnlineSource {
            source: sgdb.clone(),
            provides: ART,
            storeless_only: false,
        }],
    );
    assert!(!resolver.needs_lookup(&s.game));
    resolver.lookup(&s.game);
    assert_eq!(sgdb.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn failed_lookups_are_retried_and_empty_ones_are_not() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path());
    let sgdb = Counting::new("sgdb", &s.game, Metadata::default());
    *sgdb.fail.lock().unwrap() = true;
    let resolver = s.resolver(
        tmp.path(),
        Vec::new(),
        vec![OnlineSource {
            source: sgdb.clone(),
            provides: ALL,
            storeless_only: false,
        }],
    );
    resolver.lookup(&s.game);
    let game = s.repos.game(&s.game.id).unwrap().unwrap();
    assert!(
        resolver.needs_lookup(&game),
        "network failure: ask again later"
    );
    *sgdb.fail.lock().unwrap() = false;
    resolver.lookup(&game);
    let game = s.repos.game(&s.game.id).unwrap().unwrap();
    assert!(!resolver.needs_lookup(&game), "nothing found: remembered");
}

#[test]
fn public_stores_are_asked_for_storeless_games_only() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path());
    let mine = Game::new(SourceId::NATIVE, "mine", "Mine");
    s.repos.upsert_game(&mine).unwrap();
    s.http.answer("https://store/c.png", 200, png(8, 12));
    let store = Counting::new(
        "store",
        &mine,
        art(ArtworkKind::Cover, "https://store/c.png"),
    );
    let resolver = s.resolver(
        tmp.path(),
        Vec::new(),
        vec![OnlineSource {
            source: store.clone(),
            provides: ALL,
            storeless_only: true,
        }],
    );
    assert!(!resolver.needs_lookup(&s.game));
    let found = Mutex::new(Vec::new());
    let run = || {
        let games = s.repos.games().unwrap();
        crate::worker::look_up_storeless(&resolver, &games, |id| {
            found.lock().unwrap().push(id.clone());
        });
    };
    run();
    run();
    assert_eq!(found.lock().unwrap().len(), 1, "told once");
    assert_eq!(store.calls.load(Ordering::SeqCst), 1);
    assert!(resolver.known(&mine, false).0.cover.is_some());
}

#[test]
fn without_keys_only_local_sources_run() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path());
    let resolver = s.resolver(tmp.path(), Vec::new(), Vec::new());
    assert!(!resolver.needs_lookup(&s.game));
    let art = resolver.lookup(&s.game);
    assert_eq!((art.cover, art.hero, art.game_changed), (None, None, false));
    assert!(s.http.calls().is_empty());
}

#[test]
fn worker_sends_disk_artwork_first_then_downloads() {
    use std::sync::mpsc;
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path());
    let other = Game::new(SourceId::GOG, "x", "Other");
    s.repos.upsert_game(&other).unwrap();
    let cover = image(tmp.path(), "c.png");
    let local = Arc::new(StaticMetadata {
        name: "local".into(),
        entries: [
            (s.game.id.clone(), art(ArtworkKind::Cover, &cover)),
            (
                other.id.clone(),
                art(ArtworkKind::Cover, "https://cdn/o.png"),
            ),
        ]
        .into(),
        fail: false,
    });
    s.http.answer("https://cdn/o.png", 200, png(10, 15));
    let resolver = Arc::new(s.resolver(tmp.path(), vec![local], Vec::new()));
    let (tx, rx) = mpsc::channel();
    let worker = crate::worker::MetadataWorker::spawn(
        resolver,
        None,
        Box::new(move |batch| tx.send(batch).unwrap()),
    );
    worker.library(vec![s.game.clone(), other.clone()]);
    let first = rx.recv().unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].game, s.game.id);
    let second = rx.recv().unwrap();
    assert_eq!(second[0].game, other.id);
    assert!(second[0].cover.is_some());
    drop(worker);
}
