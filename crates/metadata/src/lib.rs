//! Artwork and metadata: `MetadataSource` impls (Steam and Heroic local caches, SteamGridDB,
//! IGDB), the `Resolver` running the priority chain, the `ImageCache` (resized JPEGs in
//! `~/.cache/lico/artwork`) and the background `MetadataWorker`.
//! Must not contain UI code; API keys come from user config only; HTTP goes through `Http`.

pub mod cache;
pub mod heroic;
pub mod http;
pub mod igdb;
pub mod rate;
pub mod resolver;
pub mod steam_cache;
pub mod steamgriddb;
#[cfg(test)]
mod testing;
pub mod worker;

pub use cache::{DisplaySizes, ImageCache};
pub use heroic::HeroicCache;
pub use http::{CurlHttp, Http};
pub use igdb::Igdb;
pub use resolver::{GameArt, OnlineSource, Provides, Resolver};
pub use steam_cache::SteamCache;
pub use steamgriddb::SteamGridDb;
pub use worker::{ArtSink, MetadataWorker};
