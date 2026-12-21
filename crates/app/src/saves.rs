//! Save wiring: the Ludusavi manifest update (one background thread at start, ends when done)
//! and the save service (locators: manual, emulator profiles, manifest; versions).
//! Must not hold business logic: it only assembles `saves`, `launchers` and `storage`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use launchers::{StorePlaces, runners};
use lico_core::services::{GameRepository, SystemClock};
use metadata::{CurlHttp, Http};
use saves::{
    EmulatorLocator, ManifestFetcher, ManifestFiles, ManifestLocator, SaveService, UserDirs,
    Versioner,
};

use crate::games;
use crate::startup::Startup;

/// The manifest is big (17 MB): a longer time limit than metadata calls.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// Downloads the manifest with `curl`.
struct CurlFetcher {
    url: String,
    http: CurlHttp,
}

impl ManifestFetcher for CurlFetcher {
    fn fetch(&self) -> Result<String, String> {
        let response = self.http.get(&self.url, &[]).map_err(|e| e.to_string())?;
        if !response.ok() {
            return Err(format!("HTTP {}", response.status));
        }
        String::from_utf8(response.body).map_err(|e| e.to_string())
    }
}

/// The Linux user's folders for manifest paths.
fn user_dirs(startup: &Startup) -> UserDirs {
    let home = startup
        .paths
        .home
        .clone()
        .unwrap_or_else(|| PathBuf::from("/"));
    let parent = |p: &PathBuf, default: &str| {
        p.parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(default))
    };
    UserDirs {
        xdg_data: parent(&startup.paths.data, ".local/share"),
        xdg_config: parent(&startup.paths.config, ".config"),
        user: std::env::var("USER").unwrap_or_else(|_| {
            home.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        }),
        home,
    }
}

/// Updates the manifest copy and the games' save rules in a background thread (not in demo).
pub fn start_manifest_update(startup: &Startup) {
    if startup.demo {
        return;
    }
    let config = startup.config.saves.clone();
    let files = ManifestFiles {
        dir: startup.paths.cache.join("ludusavi"),
    };
    let database = startup.database.clone();
    let spawned = std::thread::Builder::new()
        .name("lico-saves-manifest".into())
        .spawn(move || {
            let games = match database.games() {
                Ok(games) => games,
                Err(err) => {
                    tracing::warn!(%err, "cannot read the library for save rules");
                    return;
                }
            };
            let fetcher = CurlFetcher {
                url: config.manifest_url,
                http: CurlHttp {
                    timeout: DOWNLOAD_TIMEOUT,
                    ..CurlHttp::default()
                },
            };
            let max_age = Duration::from_secs(config.manifest_update_days * 86_400);
            let report = saves::update(
                &files,
                &fetcher,
                database.as_ref(),
                &games,
                SystemTime::now(),
                max_age,
            );
            tracing::debug!(?report, "save manifest update done");
        });
    if let Err(err) = spawned {
        tracing::warn!(%err, "cannot start the save manifest update");
    }
}

/// The save service of this PC: locators (manual, emulator profiles, manifest) and versions.
pub fn service(startup: &Startup) -> SaveService {
    let user = user_dirs(startup);
    let places = StorePlaces {
        steam_root: runners::find_steam_root(&games::steam_roots(startup)),
        prefixes: startup.paths.data.join("prefixes"),
        user: user.user.clone(),
    };
    let config = &startup.config.saves;
    let dir = config.versions_dir.as_deref().map_or_else(
        || startup.paths.data.join("save-versions"),
        |d| startup.paths.expand(d),
    );
    SaveService {
        locators: vec![
            startup.database.clone(),
            Arc::new(EmulatorLocator {
                profiles: startup.profiles.clone(),
                home: startup.paths.home.clone(),
            }),
            Arc::new(ManifestLocator {
                repo: startup.database.clone(),
                places: Arc::new(places),
                user,
            }),
        ],
        repo: startup.database.clone(),
        versioner: Versioner {
            repo: startup.database.clone(),
            dir,
            keep: usize::try_from(config.keep_versions).unwrap_or(10),
            max_bytes: config.max_version_mb.saturating_mul(1024 * 1024),
            clock: Arc::new(SystemClock),
        },
    }
}
