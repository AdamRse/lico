//! NAS wiring: the remote storage chosen by `[nas] backend` (rsync over SSH, or a mounted
//! folder) and the NAS thread, whose services are rebuilt from `config.toml` for each job so
//! settings saved in the desktop apply at once. Not started in demo.
//! Must not hold business logic: it only assembles `sync`, `saves` and `storage`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lico_core::services::{NasControl, NasJob, RemoteStorage, SaveManager, SystemClock};
use storage::config::Nas;
use sync::{
    FolderRemote, LibrarySync, NasSetup, NasWorker, RsyncRemote, RsyncSettings, SaveSync,
    SystemRunner,
};

use crate::startup::Startup;

/// The remote storage of `[nas]`; `None` for an unknown backend.
pub fn remote(cfg: &Nas, home: Option<&std::path::Path>) -> Option<Arc<dyn RemoteStorage>> {
    let expand = |p: &str| lico_core::model::text::expand_home(p, home);
    match cfg.backend.trim() {
        "rsync" => {
            let mut settings = RsyncSettings::new(cfg.host.trim());
            settings.port = cfg.port;
            settings.user = Nas::text(&cfg.user).map(str::to_owned);
            settings.key = Nas::text(&cfg.ssh_key).map(expand);
            settings.timeout = Duration::from_secs(cfg.timeout_secs);
            Some(Arc::new(RsyncRemote {
                settings,
                runner: Arc::new(SystemRunner),
            }))
        }
        // `host` is the folder where the share is mounted.
        "folder" => Some(Arc::new(FolderRemote {
            base: expand(cfg.host.trim()),
        })),
        other => {
            tracing::warn!(
                backend = other,
                "unknown NAS backend (expected rsync or folder)"
            );
            None
        }
    }
}

/// Starts the NAS thread (not in demo) and queues the saves still waiting to be sent.
pub fn start(startup: &Startup, saves: Arc<dyn SaveManager>) -> Option<Arc<NasWorker>> {
    if startup.demo {
        return None;
    }
    let file = startup.paths.config_file();
    let home = startup.paths.home.clone();
    let database = startup.database.clone();
    let profiles = startup.profiles.clone();
    let profiles_dir = startup.profiles.dir.clone();
    let scratch = startup.paths.cache.join("nas");
    let build = move || {
        let cfg = storage::config::load_or_init(&file).config.nas;
        if !cfg.enabled {
            return None;
        }
        let remote = remote(&cfg, home.as_deref())?;
        let expand = |p: &str| lico_core::model::text::expand_home(p, home.as_deref());
        let library = cfg.library_dir().map(|root| LibrarySync {
            remote: remote.clone(),
            root: PathBuf::from(root),
            games: database.clone(),
            profiles: profiles.clone(),
            profiles_dir: profiles_dir.clone(),
            games_dir: expand(&cfg.games_dir),
            scratch: scratch.clone(),
            home: home.clone(),
        });
        Some(NasSetup {
            saves: SaveSync {
                remote,
                saves: saves.clone(),
                games: database.clone(),
                states: database.clone(),
                clock: Arc::new(SystemClock),
                root: PathBuf::from(cfg.saves_dir()),
                keep: usize::try_from(cfg.keep_versions).unwrap_or(30),
            },
            library,
        })
    };
    match NasWorker::start(Box::new(build)) {
        Ok(worker) => {
            let worker = Arc::new(worker);
            if startup.config.nas.enabled {
                worker.request(NasJob::SyncWaiting);
            }
            Some(worker)
        }
        Err(err) => {
            tracing::warn!(%err, "cannot start the NAS thread");
            None
        }
    }
}
