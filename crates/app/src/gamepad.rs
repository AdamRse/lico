//! Gamepad support wiring: builds the online lookup (Steam and GOG stores, no key needed) and
//! runs it for the desktop in a thread that sleeps until the library changes (the console uses
//! the metadata worker, see `art`). Must not hold business logic.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use lico_core::services::SystemClock;
use metadata::{CurlHttp, GamepadLookup, GogStore, Http, SteamStore};

use crate::startup::Startup;

/// The lookup; `None` in demo mode (invented games) or when `[metadata] gamepad_lookup` is off.
pub fn lookup(startup: &Startup) -> Option<GamepadLookup> {
    let config = &startup.config.metadata;
    if startup.demo || !config.gamepad_lookup {
        return None;
    }
    let http: Arc<dyn Http> = Arc::new(CurlHttp::default());
    Some(GamepadLookup {
        sources: vec![
            Arc::new(GogStore::new(http.clone())),
            Arc::new(SteamStore::new(http)),
        ],
        games: startup.database.clone(),
        clock: Arc::new(SystemClock),
        retry_after: Duration::from_secs(config.retry_days * 86_400),
    })
}

/// Starts the desktop thread and looks up the current library; calling the result looks again
/// (after a refresh or a new game). The thread ends when the result is dropped.
pub fn start(startup: &Startup) -> ui_desktop::LibraryChanged {
    let Some(lookup) = lookup(startup) else {
        return Arc::new(|| {});
    };
    let (sender, requests) = mpsc::channel::<()>();
    let _ = sender.send(());
    let started = std::thread::Builder::new()
        .name("lico-gamepad".into())
        .spawn(move || {
            while requests.recv().is_ok() {
                // One run covers every request already waiting.
                while requests.try_recv().is_ok() {}
                match lookup.games.games() {
                    Ok(mut games) => {
                        games.retain(|g| g.installed);
                        lookup.run(&games, |_| {});
                    }
                    Err(err) => tracing::warn!(%err, "cannot read the library"),
                }
            }
        });
    if let Err(err) = started {
        tracing::warn!(%err, "cannot start the gamepad support thread");
    }
    Arc::new(move || {
        let _ = sender.send(());
    })
}
