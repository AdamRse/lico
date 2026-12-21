//! `--demo`: fills an in-memory database with fake games and play sessions, so the UIs can be
//! tried without touching the user's library. The two native demo games really run
//! (`sleep 20` and `false`) to test launching, end detection and the error message.

use std::time::{Duration, SystemTime};

use lico_core::CoreResult;
use lico_core::model::{Game, PlaySession, SourceId};
use lico_core::services::{GameRepository, PlayHistory};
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

/// Writes the demo games and a few play sessions.
pub fn seed(db: &Database) -> CoreResult<()> {
    let sources = [
        (SourceId::STEAM, &STEAM[..]),
        (SourceId::EPIC, &EPIC[..]),
        (SourceId::GOG, &GOG[..]),
        (SourceId::EMULATOR, &EMULATOR[..]),
    ];
    for (source, titles) in sources {
        for (i, title) in titles.iter().enumerate() {
            db.upsert_game(&Game::new(source.clone(), format!("demo-{i}"), *title))?;
        }
    }
    db.upsert_game(&native("demo-timer", "Demo timer (20 s)", "sleep", "20"))?;
    db.upsert_game(&native("demo-crash", "Demo crash", "false", ""))?;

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
