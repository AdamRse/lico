//! `Igdb` (implements `MetadataSource`): genres, description, cover and wide artwork from
//! igdb.com, looked up by title (first search result). Needs a Twitch client id + secret
//! (IGDB's login); the access token is asked once and renewed when it expires.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lico_core::model::{Artwork, ArtworkKind, Game, Metadata};
use lico_core::services::MetadataSource;
use lico_core::{CoreError, CoreResult};
use serde_json::Value;

use crate::http::{Http, encode};
use crate::rate::RateLimiter;

const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
const GAMES_URL: &str = "https://api.igdb.com/v4/games";
const IMAGES: &str = "https://images.igdb.com/igdb/image/upload";

/// igdb.com client.
pub struct Igdb {
    client_id: String,
    secret: String,
    http: Arc<dyn Http>,
    limiter: RateLimiter,
    token: Mutex<Option<(String, Instant)>>,
}

impl Igdb {
    /// Client with the user's Twitch app credentials; IGDB allows 4 requests per second.
    pub fn new(client_id: String, secret: String, http: Arc<dyn Http>) -> Self {
        Self {
            client_id,
            secret,
            http,
            limiter: RateLimiter::new(Duration::from_millis(260)),
            token: Mutex::new(None),
        }
    }

    fn token(&self) -> CoreResult<String> {
        let mut token = self.token.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((value, until)) = token.as_ref()
            && Instant::now() < *until
        {
            return Ok(value.clone());
        }
        let body = format!(
            "client_id={}&client_secret={}&grant_type=client_credentials",
            encode(&self.client_id),
            encode(&self.secret)
        );
        let resp = self
            .http
            .post(
                TOKEN_URL,
                &[("Content-Type", "application/x-www-form-urlencoded")],
                &body,
            )
            .map_err(|e| CoreError::backend("Twitch login unreachable", e))?;
        if !resp.ok() {
            return Err(CoreError::backend(
                "IGDB login refused (check the client id and secret)",
                std::io::Error::other(format!("HTTP {}", resp.status)),
            ));
        }
        let doc: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| CoreError::backend("Twitch sent unreadable data", e))?;
        let value = doc
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                CoreError::backend("Twitch login", std::io::Error::other("no access token"))
            })?
            .to_owned();
        let secs = doc
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(3600);
        // Renew a minute early so a token never expires mid-request.
        let until = Instant::now() + Duration::from_secs(secs.saturating_sub(60));
        *token = Some((value.clone(), until));
        Ok(value)
    }

    fn search(&self, title: &str) -> CoreResult<Option<Value>> {
        let token = self.token()?;
        self.limiter.wait();
        let query = format!(
            "search \"{}\"; fields name,summary,genres.name,cover.image_id,artworks.image_id; limit 1;",
            title.replace(['"', '\\'], " ")
        );
        let auth = format!("Bearer {token}");
        let resp = self
            .http
            .post(
                GAMES_URL,
                &[("Client-ID", &self.client_id), ("Authorization", &auth)],
                &query,
            )
            .map_err(|e| CoreError::backend("IGDB unreachable", e))?;
        if !resp.ok() {
            if resp.status == 401 {
                // Token revoked early: ask a new one next time.
                *self.token.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            return Err(CoreError::backend(
                "IGDB request failed",
                std::io::Error::other(format!("HTTP {}", resp.status)),
            ));
        }
        let doc: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| CoreError::backend("IGDB sent unreadable data", e))?;
        Ok(doc.as_array().and_then(|a| a.first().cloned()))
    }
}

impl MetadataSource for Igdb {
    fn name(&self) -> &str {
        "igdb"
    }

    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        let Some(found) = self.search(&game.title)? else {
            return Ok(None);
        };
        let image = |v: Option<&Value>, size: &str| {
            v.and_then(|i| i.get("image_id")?.as_str())
                .map(|id| format!("{IMAGES}/{size}/{id}.jpg"))
        };
        let mut artwork = Vec::new();
        if let Some(location) = image(found.get("cover"), "t_cover_big_2x") {
            artwork.push(Artwork {
                kind: ArtworkKind::Cover,
                location,
            });
        }
        let wide = found.get("artworks").and_then(|a| a.as_array()?.first());
        if let Some(location) = image(wide, "t_1080p") {
            artwork.push(Artwork {
                kind: ArtworkKind::Hero,
                location,
            });
        }
        let genres = found
            .get("genres")
            .and_then(Value::as_array)
            .map(|g| {
                g.iter()
                    .filter_map(|x| x.get("name")?.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Some(Metadata {
            title: None,
            description: found
                .get("summary")
                .and_then(Value::as_str)
                .map(str::to_owned),
            genres,
            artwork,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHttp;
    use lico_core::model::SourceId;

    #[test]
    fn logs_in_once_and_maps_fields() {
        let http = Arc::new(FakeHttp::default());
        http.json(TOKEN_URL, r#"{"access_token":"t","expires_in":5000}"#);
        http.json(
            GAMES_URL,
            r#"[{"name":"Hades","summary":"Escape.","genres":[{"name":"Roguelike"},{"name":"Indie"}],
                "cover":{"image_id":"co1"},"artworks":[{"image_id":"ar1"}]}]"#,
        );
        let igdb = Igdb::new("id".into(), "s".into(), http.clone());
        let game = Game::new(SourceId::EPIC, "h", "Hades \"GOTY\"");
        let meta = igdb.fetch(&game).unwrap().unwrap();
        assert_eq!(meta.genres, vec!["Roguelike", "Indie"]);
        assert_eq!(meta.description.as_deref(), Some("Escape."));
        assert_eq!(
            meta.artwork(ArtworkKind::Cover),
            Some("https://images.igdb.com/igdb/image/upload/t_cover_big_2x/co1.jpg")
        );
        assert!(
            meta.artwork(ArtworkKind::Hero)
                .unwrap()
                .ends_with("t_1080p/ar1.jpg")
        );
        igdb.fetch(&game).unwrap();
        let calls = http.calls();
        assert_eq!(calls.iter().filter(|c| c.starts_with(TOKEN_URL)).count(), 1);
        assert!(calls[1].contains("search \"Hades  GOTY \""));
    }

    #[test]
    fn refused_login_is_an_error_and_no_result_is_none() {
        let http = Arc::new(FakeHttp::default());
        let igdb = Igdb::new("id".into(), "bad".into(), http.clone());
        let game = Game::new(SourceId::GOG, "x", "X");
        assert!(igdb.fetch(&game).is_err());
        http.json(TOKEN_URL, r#"{"access_token":"t","expires_in":5000}"#);
        http.json(GAMES_URL, "[]");
        assert_eq!(igdb.fetch(&game).unwrap(), None);
    }
}
