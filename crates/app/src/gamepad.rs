//! Gamepad support wiring: builds the online lookup (Steam and GOG stores, no key needed), run by
//! the threads of `art`. Must not hold business logic.

use std::sync::Arc;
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
