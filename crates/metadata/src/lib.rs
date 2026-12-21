//! MetadataSource priority chain (override, local caches, SteamGridDB, IGDB) and image cache.
//! Must not contain UI code; API keys come from user config only.
//! For now: `SteamCache` (Steam's local artwork); the rest comes with step 16.

pub mod steam_cache;

pub use steam_cache::SteamCache;
