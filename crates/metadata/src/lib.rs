//! Artwork and metadata: `MetadataSource` impls (Steam and Heroic local caches, SteamGridDB,
//! IGDB, and without any key `GogInfo` and `SteamInfo`), the `Resolver` running the priority chain, the `ImageCache` (resized JPEGs in
//! `~/.cache/lico/artwork`), gamepad support (`GamepadLookup`: Steam and GOG stores) and the
//! background `MetadataWorker`.
//! Must not contain UI code; API keys come from user config only; HTTP goes through `Http`.

pub mod cache;
pub mod gamepad;
pub mod gog_store;
pub mod heroic;
pub mod http;
pub mod igdb;
pub mod rate;
pub mod resolver;
pub mod steam_cache;
pub mod steam_store;
pub mod steamgriddb;
pub mod store_info;
#[cfg(test)]
mod testing;
pub mod worker;

pub use cache::{DisplaySizes, ImageCache};
pub use gamepad::GamepadLookup;
pub use gog_store::GogStore;
pub use heroic::HeroicCache;
pub use http::{CurlHttp, Http};
pub use igdb::Igdb;
pub use resolver::{OnlineSource, Provides, Resolver};
pub use steam_cache::SteamCache;
pub use steam_store::SteamStore;
pub use steamgriddb::SteamGridDb;
pub use store_info::{GogInfo, SteamInfo};
pub use worker::{ArtSink, MetadataWorker, look_up_storeless};
