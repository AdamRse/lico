//! `SteamInfo` and `GogInfo` (implement `MetadataSource`): cover, wide image, description and
//! genres from the public pages of the Steam and GOG stores, without any key, in the user's
//! language. Steam is asked by exact title, GOG by the product id its installers leave.

use std::sync::Arc;

use lico_core::CoreResult;
use lico_core::model::native::attr;
use lico_core::model::{Artwork, ArtworkKind, Game, Metadata, SourceId};
use lico_core::services::MetadataSource;
use serde_json::{Value, json};

use crate::gog_store::GogStore;
use crate::http::encode;
use crate::steam_store::{DETAILS, SteamStore};

const ITEMS: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";
const IMAGES: &str = "https://shared.steamstatic.com/store_item_assets";

/// Whether the UI language `code` (`fr`, `pt_BR`...) is French, the only translation of lico.
fn french(code: &str) -> bool {
    code.to_lowercase().starts_with("fr")
}

/// Information of the Steam store.
pub struct SteamInfo {
    pub store: Arc<SteamStore>,
    /// UI language code.
    pub language: String,
}

impl SteamInfo {
    fn language(&self) -> &'static str {
        if french(&self.language) {
            "french"
        } else {
            "english"
        }
    }

    /// Recent games have a random part in the address of their images: they must be asked.
    fn artwork(&self, appid: &str) -> CoreResult<Vec<Artwork>> {
        let Ok(id) = appid.parse::<u64>() else {
            return Ok(Vec::new());
        };
        let question = json!({
            "ids": [{"appid": id}],
            "context": {"language": self.language(), "country_code": "US"},
            "data_request": {"include_assets": true},
        });
        let url = format!("{ITEMS}?input_json={}", encode(&question.to_string()));
        let doc = self.store.get(&url)?;
        Ok(doc
            .pointer("/response/store_items/0/assets")
            .map(images)
            .unwrap_or_default())
    }
}

fn images(assets: &Value) -> Vec<Artwork> {
    let text = |key: &str| assets.get(key).and_then(Value::as_str);
    let Some(address) = text("asset_url_format") else {
        return Vec::new();
    };
    [
        (
            ArtworkKind::Cover,
            ["library_capsule_2x", "library_capsule"],
        ),
        (ArtworkKind::Hero, ["library_hero", "library_hero_2x"]),
    ]
    .into_iter()
    .filter_map(|(kind, keys)| {
        let file = keys.into_iter().find_map(text)?;
        Some(Artwork {
            kind,
            location: format!("{IMAGES}/{}", address.replace("${FILENAME}", file)),
        })
    })
    .collect()
}

impl MetadataSource for SteamInfo {
    fn name(&self) -> &str {
        "steam-store"
    }

    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        let found = if game.source == SourceId::STEAM {
            Some(game.external_id.clone())
        } else {
            self.store.search(&game.title)?
        };
        let Some(appid) = found else {
            return Ok(None);
        };
        let url = format!(
            "{DETAILS}?appids={}&filters=basic,genres&l={}",
            encode(&appid),
            self.language()
        );
        let doc = self.store.get(&url)?;
        let data = doc.get(&appid).and_then(|entry| entry.get("data"));
        let genres = data.and_then(|d| d.get("genres")?.as_array());
        Ok(Some(Metadata {
            title: None,
            description: data
                .and_then(|d| d.get("short_description")?.as_str())
                .map(plain_text)
                .filter(|text| !text.is_empty()),
            genres: names(genres, "description"),
            artwork: self.artwork(&appid)?,
        }))
    }
}

/// The texts `key` of a list.
fn names(list: Option<&Vec<Value>>, key: &str) -> Vec<String> {
    list.into_iter()
        .flatten()
        .filter_map(|item| Some(item.get(key)?.as_str()?.to_owned()))
        .collect()
}

/// Steam writes these characters the HTML way.
fn plain_text(html: &str) -> String {
    [
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(html.trim().to_owned(), |text, (code, plain)| {
        text.replace(code, plain)
    })
}

/// Information of gog.com.
pub struct GogInfo {
    pub store: Arc<GogStore>,
    /// UI language code.
    pub language: String,
}

impl MetadataSource for GogInfo {
    fn name(&self) -> &str {
        "gog-store"
    }

    /// Without description: GOG only has whole pages of advertising.
    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        let id = if game.source == SourceId::GOG {
            Some(game.external_id.as_str())
        } else {
            game.attribute(attr::GOG_ID)
        };
        let Some(id) = id else {
            return Ok(None);
        };
        let locale = if french(&self.language) {
            "?locale=fr-FR"
        } else {
            "?locale=en-US"
        };
        let Some(doc) = self.store.product(id, locale)? else {
            return Ok(None);
        };
        let image = |kind, name: &str| {
            let location = doc.pointer(&format!("/_links/{name}/href"))?.as_str()?;
            Some(Artwork {
                kind,
                location: location.to_owned(),
            })
        };
        let tags = doc.pointer("/_embedded/tags").and_then(Value::as_array);
        Ok(Some(Metadata {
            title: None,
            description: None,
            genres: names(tags, "name"),
            artwork: [
                image(ArtworkKind::Cover, "boxArtImage"),
                image(ArtworkKind::Hero, "galaxyBackgroundImage")
                    .or_else(|| image(ArtworkKind::Hero, "backgroundImage")),
            ]
            .into_iter()
            .flatten()
            .collect(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::gog_store::PRODUCTS;
    use crate::rate::RateLimiter;
    use crate::steam_store::SEARCH;
    use crate::testing::FakeHttp;

    fn steam(http: &Arc<FakeHttp>, language: &str) -> SteamInfo {
        SteamInfo {
            store: Arc::new(SteamStore {
                http: http.clone(),
                limiter: RateLimiter::new(Duration::ZERO),
            }),
            language: language.into(),
        }
    }

    #[test]
    fn steam_is_asked_by_exact_title_in_the_users_language() {
        let http = Arc::new(FakeHttp::default());
        http.json(
            &format!("{SEARCH}?term=Reanimal&l=english&cc=US"),
            r#"{"items":[{"name":"REANIMAL: Red Flags","id":8},{"name":"REANIMAL","id":7}]}"#,
        );
        http.json(
            &format!("{DETAILS}?appids=7&filters=basic,genres&l=french"),
            r#"{"7":{"data":{"short_description":"L&#39;enfer &amp; l'île.",
                "genres":[{"id":"25","description":"Aventure"}]}}}"#,
        );
        let info = steam(&http, "fr");
        // The images' address holds the whole question: read it from a first call.
        let game = Game::new(SourceId::NATIVE, "r", "Reanimal");
        assert!(info.fetch(&game).is_err(), "images not answered");
        let url = http.calls().last().unwrap().clone();
        assert!(url.starts_with(ITEMS));
        http.json(
            &url,
            r#"{"response":{"store_items":[{"assets":{
                "asset_url_format":"steam/apps/7/${FILENAME}?t=1",
                "library_capsule":"a/c.jpg","library_hero":"b/h.jpg"}}]}}"#,
        );
        let found = info.fetch(&game).unwrap().unwrap();
        assert_eq!(found.description.as_deref(), Some("L'enfer & l'île."));
        assert_eq!(found.genres, ["Aventure"]);
        assert_eq!(
            found.artwork(ArtworkKind::Cover),
            Some(format!("{IMAGES}/steam/apps/7/a/c.jpg?t=1").as_str())
        );
        assert!(
            found
                .artwork(ArtworkKind::Hero)
                .unwrap()
                .contains("b/h.jpg")
        );

        http.json(
            &format!("{SEARCH}?term=Other&l=english&cc=US"),
            r#"{"items":[{"name":"Another","id":9}]}"#,
        );
        let other = Game::new(SourceId::NATIVE, "o", "Other");
        assert_eq!(info.fetch(&other).unwrap(), None, "no guess");
    }

    #[test]
    fn gog_is_asked_by_product_id() {
        let http = Arc::new(FakeHttp::default());
        http.json(
            &format!("{PRODUCTS}/12?locale=en-US"),
            r#"{"_links":{"boxArtImage":{"href":"https://i/box.jpg"},
                "backgroundImage":{"href":"https://i/back.jpg"}},
                "_embedded":{"tags":[{"name":"Horror"}]}}"#,
        );
        let info = GogInfo {
            store: Arc::new(GogStore {
                http: http.clone(),
                limiter: RateLimiter::new(Duration::ZERO),
            }),
            language: "en".into(),
        };
        let mut game = Game::new(SourceId::NATIVE, "g", "G");
        assert_eq!(info.fetch(&game).unwrap(), None);
        assert!(http.calls().is_empty(), "nothing to ask");
        game.attributes.insert(attr::GOG_ID.into(), "12".into());
        let found = info.fetch(&game).unwrap().unwrap();
        assert_eq!(found.artwork(ArtworkKind::Cover), Some("https://i/box.jpg"));
        assert_eq!(found.artwork(ArtworkKind::Hero), Some("https://i/back.jpg"));
        assert_eq!(found.genres, ["Horror"]);
    }
}
