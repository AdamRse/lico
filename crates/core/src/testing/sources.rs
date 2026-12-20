//! Mocks of per-source services: scanner, launcher, metadata source, save locator.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::error::{CoreError, CoreResult};
use crate::model::{CommandTemplate, Game, GameId, Metadata, SaveLocation, SourceId, TemplateVars};
use crate::services::{
    Launcher, LibraryScanner, MetadataSource, ProcessRunner, RunningProcess, SaveLocator, Sourced,
};

/// Scanner returning a fixed list of games.
#[derive(Debug, Clone)]
pub struct StaticScanner {
    pub source: SourceId,
    pub games: Vec<Game>,
}

impl Sourced for StaticScanner {
    fn source(&self) -> SourceId {
        self.source.clone()
    }
}

impl LibraryScanner for StaticScanner {
    fn scan(&self) -> CoreResult<Vec<Game>> {
        Ok(self.games.clone())
    }
}

/// Launcher rendering `template` with the game's `external_id`, `title` and attributes,
/// then spawning it through `runner`.
pub struct FakeLauncher {
    pub source: SourceId,
    pub template: CommandTemplate,
    pub runner: Arc<dyn ProcessRunner>,
}

impl Sourced for FakeLauncher {
    fn source(&self) -> SourceId {
        self.source.clone()
    }
}

impl Launcher for FakeLauncher {
    fn launch(&self, game: &Game) -> CoreResult<Box<dyn RunningProcess>> {
        if game.source != self.source {
            return Err(CoreError::Unsupported {
                game: game.id.to_string(),
                reason: format!("not a `{}` game", self.source),
            });
        }
        let mut vars: TemplateVars = game.attributes.clone();
        vars.insert("external_id".into(), game.external_id.clone());
        vars.insert("title".into(), game.title.clone());
        let spec = self.template.render(&vars)?;
        self.runner.spawn(&spec)
    }
}

/// Metadata source answering from a map; fails on every call if `fail` is set.
#[derive(Debug, Clone, Default)]
pub struct StaticMetadata {
    pub name: String,
    pub entries: BTreeMap<GameId, Metadata>,
    pub fail: bool,
}

impl MetadataSource for StaticMetadata {
    fn name(&self) -> &str {
        &self.name
    }

    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        if self.fail {
            return Err(CoreError::backend("metadata fetch failed", "mock failure"));
        }
        Ok(self.entries.get(&game.id).cloned())
    }
}

/// Save locator returning the same locations for every game; fails if `fail` is set.
#[derive(Debug, Clone, Default)]
pub struct StaticSaveLocator {
    pub name: String,
    pub locations: Vec<SaveLocation>,
    pub fail: bool,
}

impl SaveLocator for StaticSaveLocator {
    fn name(&self) -> &str {
        &self.name
    }

    fn locate(&self, _game: &Game) -> CoreResult<Vec<SaveLocation>> {
        if self.fail {
            return Err(CoreError::backend("save lookup failed", "mock failure"));
        }
        Ok(self.locations.clone())
    }
}
