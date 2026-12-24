//! `GogStore` (implements `GamepadSource`): gamepad support of GOG games from GOG's public
//! product API (no key); `GogInfo` uses it for artwork. GOG only says "controller support" or nothing, without a middle level.

use std::sync::Arc;
use std::time::Duration;

use lico_core::model::{Game, GamepadSupport, SourceId};
use lico_core::services::GamepadSource;
use lico_core::{CoreError, CoreResult};
use serde_json::Value;

use crate::http::{Http, encode};
use crate::rate::RateLimiter;

pub(crate) const PRODUCTS: &str = "https://api.gog.com/v2/games";

/// gog.com product API client.
pub struct GogStore {
    pub(crate) http: Arc<dyn Http>,
    pub(crate) limiter: RateLimiter,
}

impl GogStore {
    pub fn new(http: Arc<dyn Http>) -> Self {
        Self {
            http,
            limiter: RateLimiter::new(Duration::from_millis(500)),
        }
    }

    /// The page of a product; `None` if it is no longer sold. `query`: `?key=value` or empty.
    pub(crate) fn product(&self, id: &str, query: &str) -> CoreResult<Option<Value>> {
        self.limiter.wait();
        let url = format!("{PRODUCTS}/{}{query}", encode(id));
        let resp = self
            .http
            .get(&url, &[])
            .map_err(|e| CoreError::backend("GOG unreachable", e))?;
        if resp.status == 404 {
            return Ok(None);
        }
        if !resp.ok() {
            return Err(CoreError::backend(
                "GOG request failed",
                std::io::Error::other(format!("HTTP {}", resp.status)),
            ));
        }
        serde_json::from_slice(&resp.body)
            .map(Some)
            .map_err(|e| CoreError::backend("GOG sent unreadable data", e))
    }
}

impl GamepadSource for GogStore {
    fn name(&self) -> &str {
        "gog-store"
    }

    fn support(&self, game: &Game) -> CoreResult<Option<GamepadSupport>> {
        if game.source != SourceId::GOG {
            return Ok(None);
        }
        let Some(doc) = self.product(&game.external_id, "")? else {
            return Ok(None);
        };
        let Some(features) = doc.pointer("/_embedded/features").and_then(Value::as_array) else {
            return Ok(None);
        };
        let supported = features
            .iter()
            .any(|f| f.get("id").and_then(Value::as_str) == Some("controller_support"));
        Ok(Some(if supported {
            GamepadSupport::Full
        } else {
            GamepadSupport::KeyboardOnly
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHttp;

    #[test]
    fn reads_the_feature_list() {
        let http = Arc::new(FakeHttp::default());
        let url = |id: &str| format!("{PRODUCTS}/{id}");
        http.json(
            &url("1"),
            r#"{"_embedded":{"features":[{"id":"single"},{"id":"controller_support"}]}}"#,
        );
        http.json(&url("2"), r#"{"_embedded":{"features":[{"id":"single"}]}}"#);
        http.json(&url("3"), r#"{"_embedded":{}}"#);
        http.answer(&url("5"), 500, Vec::new());
        let gog = GogStore::new(http.clone());
        let ask = |id: &str| gog.support(&Game::new(SourceId::GOG, id, "x"));
        assert_eq!(ask("1").unwrap(), Some(GamepadSupport::Full));
        assert_eq!(ask("2").unwrap(), Some(GamepadSupport::KeyboardOnly));
        assert_eq!(ask("3").unwrap(), None);
        assert_eq!(ask("4").unwrap(), None, "404: unknown product");
        assert!(ask("5").is_err());
        let calls = http.calls().len();
        assert_eq!(
            gog.support(&Game::new(SourceId::EPIC, "1", "x")).unwrap(),
            None
        );
        assert_eq!(http.calls().len(), calls);
    }
}
