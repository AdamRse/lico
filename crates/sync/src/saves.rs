//! `SaveSync`: keeps each game's save versions on the NAS. A sync lists the game's NAS folder,
//! detects versions made elsewhere (`foreign_versions` → conflict, the user chooses), sends the
//! local versions folder (archives + descriptions, never deleting on the NAS), then deletes the
//! oldest NAS versions beyond `keep`. Also fetches NAS versions back (reinstalled PC) and
//! resolves conflicts. State per game goes to `SyncRepository`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::model::{Game, GameId, GameSync, SyncState, archive_time, foreign_versions};
use lico_core::services::{
    Clock, GameRepository, RemoteError, RemoteProblem, RemoteResult, RemoteStorage, SaveManager,
    SyncRepository, TransferOptions,
};

/// Archive suffix of save versions.
const ARCHIVE: &str = ".tar.gz";
/// Description suffix (next to each archive).
const INFO: &str = ".info";

/// Save versions ↔ NAS.
pub struct SaveSync {
    pub remote: Arc<dyn RemoteStorage>,
    pub saves: Arc<dyn SaveManager>,
    pub games: Arc<dyn GameRepository>,
    pub states: Arc<dyn SyncRepository>,
    pub clock: Arc<dyn Clock>,
    /// Saves folder on the NAS.
    pub root: PathBuf,
    /// Versions kept per game on the NAS.
    pub keep: usize,
}

fn local(err: lico_core::CoreError) -> RemoteError {
    RemoteError::new(RemoteProblem::Local, err.to_string())
}

/// Archive names among folder entries.
fn archives(names: impl IntoIterator<Item = String>) -> Vec<String> {
    names.into_iter().filter(|n| n.ends_with(ARCHIVE)).collect()
}

impl SaveSync {
    /// NAS folder of a game (same name as its local versions folder).
    pub fn remote_folder(&self, game: &GameId) -> PathBuf {
        let local = self.saves.versions_folder(game);
        self.root
            .join(local.file_name().map(PathBuf::from).unwrap_or_default())
    }

    fn state(&self, game: &GameId) -> GameSync {
        self.states
            .sync_state(game)
            .ok()
            .flatten()
            .unwrap_or_else(|| GameSync::pending(game.clone()))
    }

    fn store(&self, state: &GameSync) {
        if let Err(err) = self.states.set_sync_state(state) {
            tracing::warn!(%err, game = %state.game, "cannot save the NAS state");
        }
    }

    /// Marks a game as waiting to be sent (its versions changed); keeps a conflict.
    pub fn mark_pending(&self, game: &GameId) -> GameSync {
        let mut state = self.state(game);
        if state.state != SyncState::Conflict {
            state.state = SyncState::Pending;
            state.detail.clear();
        }
        self.store(&state);
        state
    }

    /// Everything is to be sent again: lico's folder on the NAS is another one.
    pub fn resend_all(&self) {
        for mut state in self.states.sync_states().unwrap_or_default() {
            state.state = SyncState::Pending;
            state.detail.clear();
            self.store(&state);
        }
    }

    /// Sends the game's versions and updates its state (NAS off = pending, error = failed).
    pub fn sync_game(&self, game: &Game) -> GameSync {
        let mut state = self.state(&game.id);
        if let Err(err) = self.try_sync(game, &mut state) {
            tracing::info!(game = %game.id, %err, "save sync not done");
            if state.state != SyncState::Conflict {
                state.state = if err.problem == RemoteProblem::Unreachable {
                    SyncState::Pending
                } else {
                    SyncState::Failed
                };
                state.detail = err.detail;
            }
        }
        self.store(&state);
        state
    }

    fn try_sync(&self, game: &Game, state: &mut GameSync) -> RemoteResult<()> {
        let local_names: Vec<String> = self
            .saves
            .versions(&game.id)
            .map_err(local)?
            .into_iter()
            .map(|v| v.file)
            .collect();
        let folder = self.saves.versions_folder(&game.id);
        let remote_dir = self.remote_folder(&game.id);
        let remote_names = archives(self.remote.list(&remote_dir)?.into_iter().map(|e| e.name));
        let foreign = foreign_versions(
            &remote_names,
            &local_names,
            &state.acknowledged,
            state.synced_at.is_some(),
        );
        let newest_foreign = foreign.first().map(|s| (*s).to_owned());
        if !local_names.is_empty() && folder.is_dir() {
            self.saves.describe_versions(&game.id).map_err(local)?;
            let report = self.remote.push(
                &folder,
                &remote_dir,
                TransferOptions::default(),
                &mut |_| {},
            )?;
            tracing::info!(game = %game.id, files = report.files, bytes = report.bytes, "saves sent to the NAS");
        }
        let mut all = remote_names;
        all.extend(local_names);
        self.prune(&remote_dir, all)?;
        state.synced_at = Some(self.clock.now());
        if let Some(name) = newest_foreign {
            state.state = SyncState::Conflict;
            state.detail = name;
        } else if state.state != SyncState::Conflict {
            state.state = SyncState::Synced;
            state.detail.clear();
        }
        Ok(())
    }

    /// Looks for newer versions on the NAS of the games already sent; gives the new conflicts.
    pub fn look_for_newer(&self) -> RemoteResult<Vec<GameSync>> {
        let mut there: HashMap<String, Vec<String>> = HashMap::new();
        for file in self.remote.tree(&self.root)? {
            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
            if let Some(folder) = file.path.parent()
                && name.ends_with(ARCHIVE)
            {
                let folder = folder.to_string_lossy().into_owned();
                there.entry(folder).or_default().push(name.into_owned());
            }
        }
        let mut found = Vec::new();
        for mut state in self.states.sync_states().map_err(local)? {
            let folder = self.saves.versions_folder(&state.game);
            let folder = folder.file_name().unwrap_or_default().to_string_lossy();
            let Some(remote) = there
                .get(folder.as_ref())
                .filter(|_| state.state == SyncState::Synced)
            else {
                continue;
            };
            let versions = self.saves.versions(&state.game).map_err(local)?;
            let names: Vec<String> = versions.into_iter().map(|v| v.file).collect();
            let foreign = foreign_versions(remote, &names, &state.acknowledged, true);
            if let Some(newest) = foreign.first() {
                state.state = SyncState::Conflict;
                state.detail = (*newest).to_owned();
                self.store(&state);
                found.push(state);
            }
        }
        Ok(found)
    }

    /// Deletes the oldest NAS versions beyond `keep` (archive and description).
    fn prune(&self, remote_dir: &Path, mut names: Vec<String>) -> RemoteResult<()> {
        names.sort_by_key(|n| std::cmp::Reverse(archive_time(n)));
        names.dedup();
        let old: Vec<PathBuf> = names
            .iter()
            .skip(self.keep.max(1))
            .flat_map(|n| [remote_dir.join(n), remote_dir.join(format!("{n}{INFO}"))])
            .collect();
        if old.is_empty() {
            return Ok(());
        }
        tracing::debug!(
            count = old.len() / 2,
            "old save versions deleted on the NAS"
        );
        self.remote.delete(&old)
    }

    /// Games to send at start: waiting or failed ones, and games with versions never sent.
    pub fn waiting(&self) -> Vec<Game> {
        let states = self.states.sync_states().unwrap_or_default();
        let games = self.games.games().unwrap_or_default();
        games
            .into_iter()
            .filter(|g| match states.iter().find(|s| s.game == g.id) {
                Some(s) => matches!(s.state, SyncState::Pending | SyncState::Failed),
                None => self.saves.versions_folder(&g.id).is_dir(),
            })
            .collect()
    }

    /// Copies the game's NAS versions back and lists them here; returns how many were added.
    pub fn fetch(&self, game: &Game) -> RemoteResult<usize> {
        let folder = self.saves.versions_folder(&game.id);
        self.remote.pull(
            &self.remote_folder(&game.id),
            &folder,
            TransferOptions::default(),
            &mut |_| {},
        )?;
        self.saves.import_versions(game).map_err(local)
    }

    /// Copies back the NAS versions of every library game that has some; returns how many
    /// versions were added.
    pub fn fetch_all(&self) -> RemoteResult<usize> {
        let folders: Vec<String> = self
            .remote
            .list(&self.root)?
            .into_iter()
            .filter(|e| e.is_dir)
            .map(|e| e.name)
            .collect();
        let mut added = 0;
        for game in self.games.games().map_err(local)? {
            let name = self.saves.versions_folder(&game.id);
            let has = name
                .file_name()
                .is_some_and(|n| folders.iter().any(|f| f.as_str() == n));
            if has {
                added += self.fetch(&game)?;
            }
        }
        Ok(added)
    }

    /// Conflict answer "keep this PC's saves": the NAS versions found are ignored from now on.
    pub fn keep_local(&self, game: &Game) -> GameSync {
        let mut state = self.state(&game.id);
        if state.state == SyncState::Conflict {
            state.acknowledged = state.detail.clone();
            state.state = SyncState::Pending;
            state.detail.clear();
            self.store(&state);
        }
        self.sync_game(game)
    }

    /// Conflict answer "take the NAS saves": copies the NAS versions back and restores the
    /// newest one found (the current saves are versioned first).
    pub fn take_remote(&self, game: &Game) -> RemoteResult<GameSync> {
        let state = self.state(&game.id);
        let wanted = state.detail.clone();
        self.fetch(game)?;
        let versions = self.saves.versions(&game.id).map_err(local)?;
        let version = versions.iter().find(|v| v.file == wanted).ok_or_else(|| {
            RemoteError::new(RemoteProblem::Failed, format!("{wanted} not found"))
        })?;
        self.saves.restore(game, version).map_err(local)?;
        let mut state = self.state(&game.id);
        state.acknowledged = wanted;
        state.state = SyncState::Pending;
        state.detail.clear();
        self.store(&state);
        Ok(self.sync_game(game))
    }
}

#[cfg(test)]
mod tests;
