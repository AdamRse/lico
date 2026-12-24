//! `SteamStore` (implements `GamepadSource`): gamepad support from Steam's public store pages
//! (no key). Steam games are asked by appid; others are searched by title and only an exact
//! match counts (a wrong game would hide the right one). `SteamInfo` uses it for artwork.

use std::sync::Arc;
use std::time::Duration;

use lico_core::model::{Game, GamepadSupport, SourceId};
use lico_core::services::GamepadSource;
use lico_core::{CoreError, CoreResult};
use serde_json::Value;

use crate::http::{Http, encode};
use crate::rate::RateLimiter;

pub(crate) const DETAILS: &str = "https://store.steampowered.com/api/appdetails";
pub(crate) const SEARCH: &str = "https://store.steampowered.com/api/storesearch/";
/// Store categories "Partial Controller Support" and "Full controller support".
const PARTIAL: u64 = 18;
const FULL: u64 = 28;

/// store.steampowered.com client.
pub struct SteamStore {
    pub(crate) http: Arc<dyn Http>,
    pub(crate) limiter: RateLimiter,
}

impl SteamStore {
    /// The store refuses clients asking more than about 200 pages per 5 minutes.
    pub fn new(http: Arc<dyn Http>) -> Self {
        Self {
            http,
            limiter: RateLimiter::new(Duration::from_millis(1600)),
        }
    }

    pub(crate) fn get(&self, url: &str) -> CoreResult<Value> {
        self.limiter.wait();
        let resp = self
            .http
            .get(url, &[])
            .map_err(|e| CoreError::backend("Steam store unreachable", e))?;
        if !resp.ok() {
            return Err(CoreError::backend(
                "Steam store request failed",
                std::io::Error::other(format!("HTTP {}", resp.status)),
            ));
        }
        serde_json::from_slice(&resp.body)
            .map_err(|e| CoreError::backend("the Steam store sent unreadable data", e))
    }

    /// Appid of the store game with exactly this title.
    pub(crate) fn search(&self, title: &str) -> CoreResult<Option<String>> {
        let wanted = title_key(title);
        if wanted.is_empty() {
            return Ok(None);
        }
        // A lone dash ("Alba - A Wildlife...") makes the store find nothing.
        let term: Vec<&str> = title
            .split_whitespace()
            .filter(|word| word.contains(char::is_alphanumeric))
            .collect();
        let url = format!("{SEARCH}?term={}&l=english&cc=US", encode(&term.join(" ")));
        let doc = self.get(&url)?;
        let items = doc.get("items").and_then(Value::as_array);
        Ok(items.into_iter().flatten().find_map(|item| {
            let name = item.get("name")?.as_str()?;
            (title_key(name) == wanted)
                .then(|| item.get("id")?.as_u64().map(|id| id.to_string()))?
        }))
    }
}

impl GamepadSource for SteamStore {
    fn name(&self) -> &str {
        "steam-store"
    }

    fn support(&self, game: &Game) -> CoreResult<Option<GamepadSupport>> {
        let appid = if game.source == SourceId::STEAM {
            game.external_id.clone()
        } else {
            match self.search(&game.title)? {
                Some(appid) => appid,
                None => return Ok(None),
            }
        };
        let url = format!(
            "{DETAILS}?appids={}&filters=basic,categories&l=english",
            encode(&appid)
        );
        let doc = self.get(&url)?;
        // `null` = asked too often: not an answer.
        let entry = doc.get(&appid).ok_or_else(|| {
            CoreError::backend("Steam store", std::io::Error::other("empty answer"))
        })?;
        // `success: false`, without data: no longer sold.
        Ok(entry.get("data").map(support_of))
    }
}

fn support_of(data: &Value) -> GamepadSupport {
    let has = |id: u64| {
        data.get("categories")
            .and_then(Value::as_array)
            .is_some_and(|all| {
                all.iter()
                    .any(|c| c.get("id").and_then(Value::as_u64) == Some(id))
            })
    };
    let field = data.get("controller_support").and_then(Value::as_str);
    if field == Some("full") || has(FULL) {
        GamepadSupport::Full
    } else if field == Some("partial") || has(PARTIAL) {
        GamepadSupport::Discouraged
    } else {
        GamepadSupport::KeyboardOnly
    }
}

/// Letters and digits only, lowercased: "Alba - A Wildlife™" and "Alba: a wildlife" are equal.
fn title_key(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHttp;

    fn details(appid: &str) -> String {
        format!("{DETAILS}?appids={appid}&filters=basic,categories&l=english")
    }

    fn store(http: &Arc<FakeHttp>) -> SteamStore {
        SteamStore {
            http: http.clone(),
            limiter: RateLimiter::new(Duration::ZERO),
        }
    }

    #[test]
    fn maps_the_three_levels_by_appid() {
        let http = Arc::new(FakeHttp::default());
        http.json(
            &details("1"),
            r#"{"1":{"success":true,"data":{"controller_support":"full","categories":[{"id":28}]}}}"#,
        );
        http.json(
            &details("2"),
            r#"{"2":{"success":true,"data":{"categories":[{"id":2},{"id":18}]}}}"#,
        );
        http.json(
            &details("3"),
            r#"{"3":{"success":true,"data":{"categories":[{"id":2}]}}}"#,
        );
        http.json(&details("4"), r#"{"4":{"success":false}}"#);
        http.json(&details("5"), "null");
        let steam = store(&http);
        let ask = |id: &str| steam.support(&Game::new(SourceId::STEAM, id, "x"));
        assert_eq!(ask("1").unwrap(), Some(GamepadSupport::Full));
        assert_eq!(ask("2").unwrap(), Some(GamepadSupport::Discouraged));
        assert_eq!(ask("3").unwrap(), Some(GamepadSupport::KeyboardOnly));
        assert_eq!(ask("4").unwrap(), None, "no longer sold");
        assert!(ask("5").is_err(), "asked too often");
        assert!(ask("6").is_err(), "HTTP error");
    }

    #[test]
    fn other_games_need_the_exact_title() {
        let http = Arc::new(FakeHttp::default());
        http.json(
            &format!("{SEARCH}?term=Alba%20Wild&l=english&cc=US"),
            r#"{"items":[{"name":"Alba Wild 2","id":8},{"name":"Alba: Wild™","id":9}]}"#,
        );
        http.json(
            &details("9"),
            r#"{"9":{"success":true,"data":{"controller_support":"full"}}}"#,
        );
        http.json(
            &format!("{SEARCH}?term=Alba&l=english&cc=US"),
            r#"{"items":[{"name":"Alba Wild 2","id":8}]}"#,
        );
        let steam = store(&http);
        let ask = |title: &str| steam.support(&Game::new(SourceId::EPIC, "e", title));
        assert_eq!(ask("Alba - Wild").unwrap(), Some(GamepadSupport::Full));
        assert_eq!(ask("Alba").unwrap(), None);
        assert_eq!(ask("???").unwrap(), None);
    }
}
