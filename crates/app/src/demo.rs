//! `--demo`: fills an in-memory database with fake games and play sessions, so the UIs can be
//! tried without touching the user's library. The two native demo games really run
//! (`sleep 20` and `false`) to test launching, end detection and the error message.

use std::time::{Duration, SystemTime};

use lico_core::CoreResult;
use lico_core::model::{
    Game, GamepadSupport, PlaySession, SmartFilter, SortOrder, SourceId, Tag, gamepad,
};
use lico_core::services::{FilterRepository, GameRepository, PlayHistory};
use storage::Database;

/// Invented titles per source (no real game names).
const STEAM: [&str; 12] = [
    "Hollow Lantern",
    "Star Courier",
    "Iron Orchard",
    "Mire",
    "Pixel Raiders: Deluxe Edition",
    "Glass Harbor",
    "Night Ferry",
    "Copper Sky",
    "Velvet Circuit",
    "Ashen Tide",
    "Lumen Drift",
    "Paper Kingdoms",
];
const EPIC: [&str; 3] = ["Quiet Comet", "Rust & Rose", "The Last Lighthouse"];
const GOG: [&str; 3] = ["Moss Engine", "Granite Hearts", "Ember Valley"];
const EMULATOR: [&str; 5] = [
    "Super Bolt Bros",
    "Cave Story Tales",
    "Neon Kart 64",
    "Puzzle Tower",
    "Sky Knights",
];

/// Demo labels per game id: manual ones (`+`) and automatic ones (as a scanner would set).
const LABELS: [(&str, &[&str]); 7] = [
    ("steam:demo-0", &["+Coop", "+Favourites"]),
    ("steam:demo-1", &["+Coop"]),
    ("steam:demo-4", &["+Finished"]),
    ("epic:demo-2", &["+Favourites"]),
    ("emulator:demo-0", &["SNES", "Europe"]),
    ("emulator:demo-1", &["SNES", "USA"]),
    ("emulator:demo-2", &["Nintendo 64", "Europe", "Rev 1"]),
];

/// Demo games not made for the gamepad: hidden in console mode.
const SUPPORT: [(&str, GamepadSupport); 3] = [
    ("steam:demo-2", GamepadSupport::KeyboardOnly),
    ("steam:demo-3", GamepadSupport::Discouraged),
    ("gog:demo-0", GamepadSupport::KeyboardOnly),
];

/// Writes the demo games, labels, a smart filter and a few play sessions.
pub fn seed(db: &Database) -> CoreResult<()> {
    let sources = [
        (SourceId::STEAM, &STEAM[..]),
        (SourceId::EPIC, &EPIC[..]),
        (SourceId::GOG, &GOG[..]),
        (SourceId::EMULATOR, &EMULATOR[..]),
    ];
    for (source, titles) in sources {
        for (i, title) in titles.iter().enumerate() {
            let mut game = Game::new(source.clone(), format!("demo-{i}"), *title);
            let labels = LABELS.iter().find(|(id, _)| *id == game.id.as_str());
            let names = labels.map_or(&[][..], |(_, l)| *l);
            game.labels
                .set_auto(names.iter().filter(|n| !n.starts_with('+')).copied());
            for manual in names.iter().filter_map(|n| n.strip_prefix('+')) {
                game.labels.add_manual(manual);
            }
            if source == SourceId::EMULATOR {
                // Two profiles able to run it, to try the per-game emulator choice.
                let emulators = "snes-retroarch,snes-bsnes";
                game.attributes.insert("emulators".into(), emulators.into());
            }
            if let Some((_, support)) = SUPPORT.iter().find(|(id, _)| *id == game.id.as_str()) {
                gamepad::set_detected_support(&mut game, Some(*support), SystemTime::now());
            }
            db.upsert_game(&game)?;
        }
    }
    db.upsert_game(&native("demo-timer", "Demo timer (20 s)", "sleep", "20"))?;
    db.upsert_game(&native("demo-crash", "Demo crash", "false", ""))?;
    db.set_smart_filters(&[SmartFilter {
        name: "Coop to finish".into(),
        include: vec![Tag::label("Coop")],
        exclude: vec![Tag::label("Finished")],
        sort: Some(SortOrder::LastPlayed),
    }])?;

    let now = SystemTime::now();
    let played = [
        ("steam:demo-0", 2, 95),
        ("epic:demo-2", 26, 40),
        ("emulator:demo-1", 72, 12),
        ("steam:demo-4", 200, 310),
    ];
    for (id, hours_ago, minutes) in played {
        let Some(game) = lico_core::model::GameId::parse(id) else {
            continue;
        };
        let start = now - Duration::from_secs(hours_ago * 3600);
        let mut session = PlaySession::start(game, start);
        session.finish(start + Duration::from_secs(minutes * 60));
        db.record_session(&session)?;
    }
    Ok(())
}

/// A store-less demo game running `program args`.
fn native(id: &str, title: &str, program: &str, args: &str) -> Game {
    let mut game = Game::new(SourceId::NATIVE, id, title);
    game.attributes.insert("command".into(), program.into());
    if !args.is_empty() {
        game.attributes.insert("args".into(), args.into());
    }
    game
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_games_and_sessions() {
        let db = Database::open_in_memory().unwrap();
        seed(&db).unwrap();
        let games = db.games().unwrap();
        assert_eq!(
            games.len(),
            STEAM.len() + EPIC.len() + GOG.len() + EMULATOR.len() + 2
        );
        let id = lico_core::model::GameId::parse("steam:demo-0").unwrap();
        assert_eq!(db.play_stats(&id).unwrap().sessions, 1);
    }
}
