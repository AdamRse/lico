//! NAS wiring: the remote storage chosen by `[nas] backend` (SFTP, rsync over SSH, or a mounted
//! folder) and the NAS thread, whose services are rebuilt from `config.toml` for each job so
//! settings saved in the desktop apply at once. Not started in demo.
//! Must not hold business logic: it only assembles `sync`, `saves` and `storage`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lico_core::model::Installed;
use lico_core::model::programs::windows_runner as windows_runner_of;
use lico_core::services::{NasControl, NasJob, RemoteStorage, SaveManager, SystemClock};
use storage::config::Nas;
use storage::secrets::NAS_PASSWORD;
use storage::{Database, Secrets};
use sync::{
    BackupTarget, BackupWorker, FolderRemote, IsInstalled, LibrarySync, NasSetup, NasWorker,
    RsyncRemote, SaveSync, SftpRemote, SshSettings, SystemRunner, WindowsRunner,
};

use crate::startup::Startup;
use crate::{askpass, games};

/// Internal setting: the NAS and folder the save states are about.
const TARGET: &str = "nas_target";

/// The remote storage of `[nas]`, with the stored password if any; `None` for an unknown backend.
/// `exe`: the lico program, asked by ssh for the password.
fn remote(
    cfg: &Nas,
    home: Option<&Path>,
    secrets: &Secrets,
    exe: Option<&Path>,
    scratch: &Path,
) -> Option<Arc<dyn RemoteStorage>> {
    let expand = |p: &str| lico_core::model::text::expand_home(p, home);
    match cfg.protocol() {
        protocol @ ("sftp" | "rsync") => {
            let mut settings = SshSettings::new(cfg.host.trim());
            settings.port = cfg.port;
            settings.user = Nas::text(&cfg.user).map(str::to_owned);
            settings.key = Nas::text(&cfg.ssh_key).map(expand);
            settings.timeout = Duration::from_secs(cfg.timeout_secs);
            let mut env = Vec::new();
            if let Some(exe) = exe.filter(|_| secrets.has(NAS_PASSWORD)) {
                settings.password = true;
                env = askpass::env(exe, secrets);
            }
            if protocol == "sftp" {
                return Some(Arc::new(SftpRemote::new(settings, env)));
            }
            Some(Arc::new(RsyncRemote {
                settings,
                runner: Arc::new(SystemRunner { env }),
                scratch: scratch.join("rsync"),
            }))
        }
        // `host` is the folder where the share is mounted.
        "folder" => Some(Arc::new(FolderRemote {
            base: expand(cfg.host.trim()),
        })),
        other => {
            tracing::warn!(
                backend = other,
                "unknown NAS backend (expected sftp, rsync or folder)"
            );
            None
        }
    }
}

/// Has every save sent again when lico's folder is not the one of last time (other folder or NAS).
fn follow_target(database: &Database, cfg: &Nas, saves: &SaveSync) {
    let target = format!("{}:{}", cfg.host.trim(), cfg.folder());
    match database.setting(TARGET) {
        Ok(Some(known)) if known == target => return,
        Ok(_) => saves.resend_all(),
        Err(err) => tracing::warn!(%err, "cannot read the last NAS folder"),
    }
    if let Err(err) = database.set_setting(TARGET, &target) {
        tracing::warn!(%err, "cannot remember the NAS folder");
    }
}

/// Starts the thread saving downloaded games on the NAS (not in demo). It has its own connection.
pub fn start_backup(startup: &Startup) -> Option<Arc<BackupWorker>> {
    if startup.demo {
        return None;
    }
    let file = startup.paths.config_file();
    let home = startup.paths.home.clone();
    let secrets = Secrets::new(startup.paths.secrets_dir());
    let exe = std::env::current_exe().ok();
    // Not the NAS thread's: both work at the same time.
    let scratch = startup.paths.cache.join("nas-backup");
    let build = move || {
        let cfg = storage::config::load_or_init(&file).config.nas;
        if !cfg.enabled {
            return None;
        }
        Some(BackupTarget {
            remote: remote(&cfg, home.as_deref(), &secrets, exe.as_deref(), &scratch)?,
            root: PathBuf::from(cfg.folder()),
        })
    };
    BackupWorker::start(Box::new(build))
        .inspect_err(|err| tracing::warn!(%err, "cannot start the backup thread"))
        .ok()
        .map(Arc::new)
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
    let secrets = Secrets::new(startup.paths.secrets_dir());
    // Read now: after an update of lico while it runs, the path would be wrong.
    let exe = std::env::current_exe()
        .inspect_err(|err| tracing::warn!(%err, "cannot locate the lico program"))
        .ok();
    let apps_dir = games::apps_dir(startup);
    let check = games::install_check(startup);
    let installed: IsInstalled = Arc::new(move |p| check(p) != Installed::Missing);
    let runners = games::runners_finder(startup);
    let windows_runner: WindowsRunner = Arc::new(move || windows_runner_of(&runners()));
    let build = move || {
        let cfg = storage::config::load_or_init(&file).config.nas;
        if !cfg.enabled {
            return None;
        }
        let remote = remote(&cfg, home.as_deref(), &secrets, exe.as_deref(), &scratch)?;
        let expand = |p: &str| lico_core::model::text::expand_home(p, home.as_deref());
        let root = PathBuf::from(cfg.folder());
        let library = LibrarySync {
            remote: remote.clone(),
            root: root.clone(),
            games: database.clone(),
            profiles: profiles.clone(),
            profiles_dir: profiles_dir.clone(),
            templates: storage::config::templates(),
            apps_dir: apps_dir.clone(),
            installed: installed.clone(),
            windows_runner: windows_runner.clone(),
            runner: Arc::new(SystemRunner::default()),
            games_dir: expand(&cfg.games_dir),
            scratch: scratch.clone(),
            home: home.clone(),
        };
        let saves = SaveSync {
            remote,
            saves: saves.clone(),
            games: database.clone(),
            states: database.clone(),
            clock: Arc::new(SystemClock),
            root: root.join("saves"),
            keep: usize::try_from(cfg.keep_versions).unwrap_or(30),
        };
        follow_target(&database, &cfg, &saves);
        Some(NasSetup { saves, library })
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
