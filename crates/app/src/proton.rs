//! GE-Proton builds wiring: lico's own builds and prefix copies in the data folder, the
//! `lico-proton` thread, and `[proton]` read from `config.toml` at each use so settings saved in
//! the desktop apply at once. Not started in demo. Must not hold business logic.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use launchers::builds::{
    BuildStore, GitHub, PrefixCopies, ProtonBuilds, ProtonParts, ProtonSettings, ProtonWorker,
};
use lico_core::model::proton::Rules;
use lico_core::services::{GameEvent, SaveManager, SystemClock};

use crate::startup::Startup;

/// The builds, and their thread (ends when dropped).
pub struct Proton {
    pub builds: Arc<ProtonBuilds>,
    _worker: Option<ProtonWorker>,
}

/// lico's folder of builds.
pub fn builds_dir(startup: &Startup) -> std::path::PathBuf {
    startup.paths.data.join("proton")
}

/// Starts everything; `events` hears about prefix copies. `None` in demo or without Heroic.
pub fn start(
    startup: &Startup,
    saves: Arc<dyn SaveManager>,
    events: Option<Sender<GameEvent>>,
) -> Option<Proton> {
    if startup.demo || !startup.config.source(crate::games::HEROIC).enabled {
        return None;
    }
    let file = startup.paths.config_file();
    let days = |n: u64| Duration::from_secs(n * 86_400);
    let settings = move || {
        let proton = storage::config::load_or_init(&file).config.proton;
        ProtonSettings {
            auto: proton.auto,
            during_games: proton.during_games,
            rules: Rules {
                min_age: days(proton.min_age_days),
                change_every: days(proton.change_every_days),
            },
            max_copy_bytes: proton.max_prefix_copy_mb.saturating_mul(1024 * 1024),
        }
    };
    let builds = Arc::new(ProtonBuilds::new(ProtonParts {
        store: BuildStore::open(builds_dir(startup)),
        copies: PrefixCopies {
            dir: startup.paths.data.join("prefix-copies"),
        },
        source: Box::new(GitHub {
            url: startup.config.proton.releases_url.clone(),
        }),
        games: startup.database.clone(),
        saves,
        settings: Box::new(settings),
        clock: Arc::new(SystemClock),
        events,
    }));
    let worker = ProtonWorker::start(Arc::clone(&builds))
        .inspect_err(|err| tracing::warn!(%err, "cannot start the Proton thread"))
        .ok();
    Some(Proton {
        builds,
        _worker: worker,
    })
}
