//! In-memory repositories: games, play history, smart filters, manual saves and manifest rules,
//! save versions and their NAS state, user artwork.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use super::lock;
use crate::error::CoreResult;
use crate::model::{
    Artwork, ArtworkKind, Game, GameId, GameSync, PlaySession, PlayStats, SaveRule, SaveVersion,
    SmartFilter, SortOrder,
};
use crate::services::{
    ArtworkRepository, FilterRepository, GameRepository, PlayHistory, SaveRepository, SaveVersions,
    SyncRepository,
};

/// All repositories in one in-memory store.
#[derive(Debug, Default)]
pub struct MemoryRepos {
    pub games: Mutex<BTreeMap<GameId, Game>>,
    pub sessions: Mutex<Vec<PlaySession>>,
    pub saves: Mutex<BTreeMap<GameId, Vec<PathBuf>>>,
    /// Manifest rules per game, with the manifest version.
    pub rules: Mutex<BTreeMap<GameId, (String, Vec<SaveRule>)>>,
    /// Save versions, in insertion order.
    pub versions: Mutex<Vec<SaveVersion>>,
    pub artwork: Mutex<BTreeMap<(GameId, ArtworkKind), Artwork>>,
    /// Artwork found online, per game.
    pub fetched: Mutex<BTreeMap<GameId, Vec<Artwork>>>,
    pub filters: Mutex<Vec<SmartFilter>>,
    /// NAS state per game.
    pub sync: Mutex<BTreeMap<GameId, GameSync>>,
    pub sort: Mutex<SortOrder>,
}

impl GameRepository for MemoryRepos {
    fn upsert_game(&self, game: &Game) -> CoreResult<()> {
        let mut games = lock(&self.games);
        // Like SQLite: the first insert time is kept.
        let added_at = games.get(&game.id).and_then(|g| g.added_at);
        let mut game = game.clone();
        game.added_at = added_at.or(game.added_at);
        games.insert(game.id.clone(), game);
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

    fn all_play_stats(&self) -> CoreResult<BTreeMap<GameId, PlayStats>> {
        let all = lock(&self.sessions);
        let mut by_game: BTreeMap<GameId, Vec<&PlaySession>> = BTreeMap::new();
        for s in all.iter() {
            by_game.entry(s.game.clone()).or_default().push(s);
        }
        Ok(by_game
            .into_iter()
            .map(|(id, list)| (id, PlayStats::from_sessions(list)))
            .collect())
    }
}

impl FilterRepository for MemoryRepos {
    fn smart_filters(&self) -> CoreResult<Vec<SmartFilter>> {
        Ok(lock(&self.filters).clone())
    }

    fn set_smart_filters(&self, filters: &[SmartFilter]) -> CoreResult<()> {
        *lock(&self.filters) = filters.to_vec();
        Ok(())
    }

    fn sort_order(&self) -> CoreResult<SortOrder> {
        Ok(*lock(&self.sort))
    }

    fn set_sort_order(&self, order: SortOrder) -> CoreResult<()> {
        *lock(&self.sort) = order;
        Ok(())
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

    fn manifest_rules(&self, game: &GameId) -> CoreResult<Vec<SaveRule>> {
        Ok(lock(&self.rules)
            .get(game)
            .map(|(_, r)| r.clone())
            .unwrap_or_default())
    }

    fn set_manifest_rules(
        &self,
        game: &GameId,
        version: &str,
        rules: &[SaveRule],
    ) -> CoreResult<()> {
        lock(&self.rules).insert(game.clone(), (version.to_owned(), rules.to_vec()));
        Ok(())
    }

    fn manifest_versions(&self) -> CoreResult<BTreeMap<GameId, String>> {
        Ok(lock(&self.rules)
            .iter()
            .map(|(g, (v, _))| (g.clone(), v.clone()))
            .collect())
    }
}

impl SaveVersions for MemoryRepos {
    fn add_version(&self, version: &SaveVersion) -> CoreResult<i64> {
        let mut all = lock(&self.versions);
        let id = all.iter().map(|v| v.id).max().unwrap_or(0) + 1;
        let mut version = version.clone();
        version.id = id;
        all.push(version);
        Ok(id)
    }

    fn versions(&self, game: &GameId) -> CoreResult<Vec<SaveVersion>> {
        let mut found: Vec<SaveVersion> = lock(&self.versions)
            .iter()
            .filter(|v| v.game == *game)
            .cloned()
            .collect();
        found.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        Ok(found)
    }

    fn delete_version(&self, id: i64) -> CoreResult<()> {
        lock(&self.versions).retain(|v| v.id != id);
        Ok(())
    }
}

impl SyncRepository for MemoryRepos {
    fn sync_states(&self) -> CoreResult<Vec<GameSync>> {
        Ok(lock(&self.sync).values().cloned().collect())
    }

    fn sync_state(&self, game: &GameId) -> CoreResult<Option<GameSync>> {
        Ok(lock(&self.sync).get(game).cloned())
    }

    fn set_sync_state(&self, state: &GameSync) -> CoreResult<()> {
        lock(&self.sync).insert(state.game.clone(), state.clone());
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

    fn fetched_artwork(&self, game: &GameId) -> CoreResult<Vec<Artwork>> {
        let mut art = lock(&self.fetched).get(game).cloned().unwrap_or_default();
        art.sort_by_key(|a| a.kind);
        Ok(art)
    }

    fn set_fetched_artwork(&self, game: &GameId, artwork: &[Artwork]) -> CoreResult<()> {
        lock(&self.fetched).insert(game.clone(), artwork.to_vec());
        Ok(())
    }
}
