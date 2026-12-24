//! Artwork wiring: builds the metadata chain (user override → Steam/Heroic caches → SteamGridDB
//! → IGDB with their API keys → GOG and Steam stores for store-less games), starts the metadata
//! worker for the console and the lookups of the desktop, and gives the desktop its previews.
//! Must not hold business logic: it only assembles `metadata`.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lico_core::model::GameArt;
use lico_core::services::{GameRepository, MetadataSource, SystemClock};
use metadata::{
    CurlHttp, DisplaySizes, GogInfo, GogStore, HeroicCache, Http, Igdb, ImageCache, MetadataWorker,
    OnlineSource, Provides, Resolver, SteamCache, SteamGridDb, SteamInfo, SteamStore,
    look_up_storeless,
};
use storage::config::MetadataKeys;

use crate::games;
use crate::startup::Startup;

/// Starts the worker and asks artwork for every installed game; batches go to `sink`.
pub fn start(startup: &Startup, sink: Sender<Vec<GameArt>>) -> MetadataWorker {
    let worker = MetadataWorker::spawn(
        Arc::new(resolver(startup, true)),
        crate::gamepad::lookup(startup),
        Box::new(move |batch| {
            let _ = sink.send(batch);
        }),
    );
    match startup.database.games() {
        Ok(all) => worker.library(all.into_iter().filter(|g| g.installed).collect()),
        Err(err) => tracing::warn!(%err, "cannot read the library: no artwork"),
    }
    worker
}

/// Artwork of a game from local sources and files already downloaded (desktop previews).
pub fn preview(startup: &Startup) -> ui_desktop::ArtPreview {
    let resolver = resolver(startup, false);
    Arc::new(move |game| resolver.known(game, false).0)
}

/// The chain; `online` adds the sources whose keys are set.
fn resolver(startup: &Startup, with_online: bool) -> Resolver {
    let http: Arc<dyn Http> = Arc::new(CurlHttp::default());
    let mut local: Vec<Arc<dyn MetadataSource>> = vec![startup.database.clone()];
    let mut online = Vec::new();
    // The demo library is invented: only artwork set by hand applies.
    if !startup.demo {
        local.push(Arc::new(SteamCache {
            roots: games::steam_roots(startup),
        }));
        local.push(Arc::new(HeroicCache::new(games::heroic_dirs(startup))));
        if with_online {
            online = online_sources(startup, &http);
            tracing::info!(
                online = ?online.iter().map(|o| o.source.name().to_owned()).collect::<Vec<_>>(),
                "artwork sources ready"
            );
        }
    }
    Resolver {
        local,
        online,
        games: startup.database.clone(),
        artwork: startup.database.clone(),
        cache: ImageCache {
            dir: startup.paths.cache.join("artwork"),
            http,
            sizes: DisplaySizes::default(),
        },
        clock: Arc::new(SystemClock),
        retry_after: Duration::from_secs(startup.config.metadata.retry_days * 86_400),
    }
}

/// Starts the lookups of the desktop: images and information of the store-less games, then gamepad
/// support of all games. The thread sleeps until the first result is called (once at start, after
/// a refresh or a new game) and ends when it is dropped; the second one gets who listens to finds.
pub fn start_desktop(startup: &Startup) -> (ui_desktop::LibraryChanged, ui_desktop::InfoFound) {
    if startup.demo {
        return (Arc::new(|| {}), Arc::new(|_| {}));
    }
    let listeners: Arc<Mutex<Vec<Listener>>> = Arc::default();
    let (sender, requests) = mpsc::channel::<()>();
    let _ = sender.send(());
    let (heard, database) = (listeners.clone(), startup.database.clone());
    let resolver = resolver(startup, true);
    let gamepads = crate::gamepad::lookup(startup);
    let started = std::thread::Builder::new()
        .name("lico-lookup".into())
        .spawn(move || {
            while requests.recv().is_ok() {
                // One run covers every request already waiting.
                while requests.try_recv().is_ok() {}
                let mut games = match database.games() {
                    Ok(games) => games,
                    Err(err) => {
                        tracing::warn!(%err, "cannot read the library");
                        continue;
                    }
                };
                games.retain(|g| g.installed);
                let tell = || {
                    let heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
                    heard.iter().for_each(|listener| listener());
                };
                look_up_storeless(&resolver, &games, |_| tell());
                if let Some(gamepads) = &gamepads {
                    gamepads.run(&games, |_| tell());
                }
            }
        });
    if let Err(err) = started {
        tracing::warn!(%err, "cannot start the lookup thread");
    }
    let changed = Arc::new(move || {
        let _ = sender.send(());
    });
    let listen = move |listener| {
        let mut listeners = listeners.lock().unwrap_or_else(PoisonError::into_inner);
        listeners.push(listener);
    };
    (changed, Arc::new(listen))
}

/// Told that something was found.
type Listener = Box<dyn Fn() + Send + Sync>;

/// SteamGridDB and IGDB, each only when its keys are set, then the public pages of the stores.
fn online_sources(startup: &Startup, http: &Arc<dyn Http>) -> Vec<OnlineSource> {
    let keys = &startup.config.metadata;
    let mut online = Vec::new();
    if let Some(key) = MetadataKeys::key(&keys.steamgriddb_api_key) {
        online.push(OnlineSource {
            source: Arc::new(SteamGridDb::new(key.to_owned(), http.clone())),
            provides: Provides {
                artwork: true,
                info: false,
            },
            storeless_only: false,
        });
    }
    if let (Some(id), Some(secret)) = (
        MetadataKeys::key(&keys.igdb_client_id),
        MetadataKeys::key(&keys.igdb_client_secret),
    ) {
        online.push(OnlineSource {
            source: Arc::new(Igdb::new(id.to_owned(), secret.to_owned(), http.clone())),
            provides: Provides {
                artwork: true,
                info: true,
            },
            storeless_only: false,
        });
    }
    if keys.store_info {
        let language = &startup.config.general.language;
        // GOG first: its installers tell which game it is, a title may be shared by two.
        let stores: [Arc<dyn MetadataSource>; 2] = [
            Arc::new(GogInfo {
                store: Arc::new(GogStore::new(http.clone())),
                language: language.clone(),
            }),
            Arc::new(SteamInfo {
                store: Arc::new(SteamStore::new(http.clone())),
                language: language.clone(),
            }),
        ];
        online.extend(stores.map(|source| OnlineSource {
            source,
            provides: Provides {
                artwork: true,
                info: true,
            },
            storeless_only: true,
        }));
    }
    online
}
