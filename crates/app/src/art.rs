//! Artwork wiring: builds the metadata chain (user override → Steam/Heroic caches → SteamGridDB
//! → IGDB, online sources only with their API keys), starts the metadata worker for the
//! console and gives the desktop sheet its offline previews.
//! Must not hold business logic: it only assembles `metadata`.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use lico_core::model::GameArt;
use lico_core::services::{GameRepository, MetadataSource, SystemClock};
use metadata::{
    CurlHttp, DisplaySizes, HeroicCache, Http, Igdb, ImageCache, MetadataWorker, OnlineSource,
    Provides, Resolver, SteamCache, SteamGridDb,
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
            online = online_sources(&startup.config.metadata, &http);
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

/// SteamGridDB and IGDB, each only when its keys are set.
fn online_sources(keys: &MetadataKeys, http: &Arc<dyn Http>) -> Vec<OnlineSource> {
    let mut online = Vec::new();
    if let Some(key) = MetadataKeys::key(&keys.steamgriddb_api_key) {
        online.push(OnlineSource {
            source: Arc::new(SteamGridDb::new(key.to_owned(), http.clone())),
            provides: Provides {
                artwork: true,
                info: false,
            },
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
        });
    }
    online
}
