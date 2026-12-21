//! `SteamGridDb` (implements `MetadataSource`): covers and wide images from steamgriddb.com.
//! Steam games are looked up by appid, others by title (first search result). Needs the user's
//! API key; only PNG/JPEG static images are asked (what the image cache decodes).

use std::sync::Arc;
use std::time::Duration;

use lico_core::model::{Artwork, ArtworkKind, Game, Metadata, SourceId};
use lico_core::services::MetadataSource;
use lico_core::{CoreError, CoreResult};
use serde_json::Value;

use crate::http::{Http, encode};
use crate::rate::RateLimiter;

const API: &str = "https://www.steamgriddb.com/api/v2";
/// Image filters added to every grid/hero query.
const FILTERS: &str = "mimes=image/png,image/jpeg&types=static";

/// steamgriddb.com client.
pub struct SteamGridDb {
    key: String,
    http: Arc<dyn Http>,
    limiter: RateLimiter,
}

impl SteamGridDb {
    /// Client with the user's API key; at most 4 requests per second.
    pub fn new(key: String, http: Arc<dyn Http>) -> Self {
        Self {
            key,
            http,
            limiter: RateLimiter::new(Duration::from_millis(250)),
        }
    }

    /// `data` of a JSON answer; `None` on 404 (unknown game).
    fn call(&self, path: &str) -> CoreResult<Option<Value>> {
        self.limiter.wait();
        let auth = format!("Bearer {}", self.key);
        let resp = self
            .http
            .get(&format!("{API}{path}"), &[("Authorization", &auth)])
            .map_err(|e| CoreError::backend("SteamGridDB unreachable", e))?;
        if resp.status == 404 {
            return Ok(None);
        }
        if !resp.ok() {
            let why = if resp.status == 401 || resp.status == 403 {
                "API key refused".to_owned()
            } else {
                format!("HTTP {}", resp.status)
            };
            return Err(CoreError::backend(
                "SteamGridDB request failed",
                std::io::Error::other(why),
            ));
        }
        let doc: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| CoreError::backend("SteamGridDB sent unreadable data", e))?;
        Ok(doc.get("data").cloned())
    }

    fn first_url(&self, path: &str) -> CoreResult<Option<String>> {
        Ok(self.call(path)?.and_then(|data| {
            data.as_array()?
                .iter()
                .find_map(|i| i.get("url")?.as_str().map(str::to_owned))
        }))
    }

    /// Route part identifying the game: `steam/<appid>` or `game/<sgdb id>`.
    fn game_route(&self, game: &Game) -> CoreResult<Option<String>> {
        if game.source == SourceId::STEAM {
            return Ok(Some(format!("steam/{}", game.external_id)));
        }
        let found = self.call(&format!("/search/autocomplete/{}", encode(&game.title)))?;
        Ok(found
            .and_then(|d| d.as_array()?.first()?.get("id")?.as_u64())
            .map(|id| format!("game/{id}")))
    }
}

impl MetadataSource for SteamGridDb {
    fn name(&self) -> &str {
        "steamgriddb"
    }

    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        let Some(route) = self.game_route(game)? else {
            return Ok(None);
        };
        let mut artwork = Vec::new();
        let queries = [
            (
                ArtworkKind::Cover,
                format!("/grids/{route}?dimensions=600x900&{FILTERS}"),
            ),
            (ArtworkKind::Hero, format!("/heroes/{route}?{FILTERS}")),
        ];
        for (kind, path) in queries {
            if let Some(location) = self.first_url(&path)? {
                artwork.push(Artwork { kind, location });
            }
        }
        Ok((!artwork.is_empty()).then(|| Metadata {
            artwork,
            ..Metadata::default()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHttp;

    #[test]
    fn steam_games_by_appid_others_by_search() {
        let http = Arc::new(FakeHttp::default());
        http.json(
            &format!("{API}/grids/steam/620?dimensions=600x900&{FILTERS}"),
            r#"{"success":true,"data":[{"url":"https://cdn/c.png"}]}"#,
        );
        http.json(
            &format!("{API}/search/autocomplete/Alba%20X"),
            r#"{"success":true,"data":[{"id":42,"name":"Alba"}]}"#,
        );
        http.json(
            &format!("{API}/heroes/game/42?{FILTERS}"),
            r#"{"success":true,"data":[{"url":"https://cdn/h.jpg"}]}"#,
        );
        let sgdb = SteamGridDb::new("k".into(), http.clone());
        let portal = sgdb
            .fetch(&Game::new(SourceId::STEAM, "620", "Portal 2"))
            .unwrap()
            .unwrap();
        assert_eq!(
            portal.artwork(ArtworkKind::Cover),
            Some("https://cdn/c.png")
        );
        assert_eq!(portal.artwork(ArtworkKind::Hero), None);
        let alba = sgdb
            .fetch(&Game::new(SourceId::EPIC, "a", "Alba X"))
            .unwrap()
            .unwrap();
        assert_eq!(alba.artwork(ArtworkKind::Hero), Some("https://cdn/h.jpg"));
        let none = sgdb
            .fetch(&Game::new(SourceId::GOG, "b", "Unknown"))
            .unwrap();
        assert_eq!(none, None);
    }

    #[test]
    fn refused_key_is_an_error() {
        let http = Arc::new(FakeHttp::default());
        http.answer(
            &format!("{API}/grids/steam/1?dimensions=600x900&{FILTERS}"),
            401,
            Vec::new(),
        );
        let sgdb = SteamGridDb::new("bad".into(), http);
        assert!(sgdb.fetch(&Game::new(SourceId::STEAM, "1", "x")).is_err());
    }
}
