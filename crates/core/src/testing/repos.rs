//! In-memory repositories: games, play history, manual saves, user artwork.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use super::lock;
use crate::error::CoreResult;
use crate::model::{Artwork, ArtworkKind, Game, GameId, PlaySession, PlayStats};
use crate::services::{ArtworkRepository, GameRepository, PlayHistory, SaveRepository};

/// All repositories in one in-memory store.
#[derive(Debug, Default)]
pub struct MemoryRepos {
    pub games: Mutex<BTreeMap<GameId, Game>>,
    pub sessions: Mutex<Vec<PlaySession>>,
    pub saves: Mutex<BTreeMap<GameId, Vec<PathBuf>>>,
    pub artwork: Mutex<BTreeMap<(GameId, ArtworkKind), Artwork>>,
}

impl GameRepository for MemoryRepos {
    fn upsert_game(&self, game: &Game) -> CoreResult<()> {
        lock(&self.games).insert(game.id.clone(), game.clone());
        Ok(())
    }

    fn game(&self, id: &GameId) -> CoreResult<Option<Game>> {
        Ok(lock(&self.games).get(id).cloned())
    }

    fn games(&self) -> CoreResult<Vec<Game>> {
        let mut games: Vec<Game> = lock(&self.games).values().cloned().collect();
        games.sort_by_key(|g| g.title.to_lowercase());
        Ok(games)
    }

    fn delete_game(&self, id: &GameId) -> CoreResult<bool> {
        Ok(lock(&self.games).remove(id).is_some())
    }
}

impl PlayHistory for MemoryRepos {
    fn record_session(&self, session: &PlaySession) -> CoreResult<()> {
        let mut all = lock(&self.sessions);
        all.retain(|s| !(s.game == session.game && s.started_at == session.started_at));
        all.push(session.clone());
        all.sort_by_key(|s| s.started_at);
        Ok(())
    }

    fn sessions(&self, game: &GameId) -> CoreResult<Vec<PlaySession>> {
        let all = lock(&self.sessions);
        Ok(all.iter().filter(|s| &s.game == game).cloned().collect())
    }

    fn play_stats(&self, game: &GameId) -> CoreResult<PlayStats> {
        Ok(PlayStats::from_sessions(&self.sessions(game)?))
    }
}

impl SaveRepository for MemoryRepos {
    fn manual_saves(&self, game: &GameId) -> CoreResult<Vec<PathBuf>> {
        Ok(lock(&self.saves).get(game).cloned().unwrap_or_default())
    }

    fn set_manual_saves(&self, game: &GameId, paths: &[PathBuf]) -> CoreResult<()> {
        lock(&self.saves).insert(game.clone(), paths.to_vec());
        Ok(())
    }
}

impl ArtworkRepository for MemoryRepos {
    fn artwork_overrides(&self, game: &GameId) -> CoreResult<Vec<Artwork>> {
        let all = lock(&self.artwork);
        Ok(all
            .iter()
            .filter(|((g, _), _)| g == game)
            .map(|(_, a)| a.clone())
            .collect())
    }

    fn set_artwork_override(&self, game: &GameId, artwork: &Artwork) -> CoreResult<()> {
        lock(&self.artwork).insert((game.clone(), artwork.kind), artwork.clone());
        Ok(())
    }

    fn clear_artwork_override(&self, game: &GameId, kind: ArtworkKind) -> CoreResult<bool> {
        Ok(lock(&self.artwork).remove(&(game.clone(), kind)).is_some())
    }
}
