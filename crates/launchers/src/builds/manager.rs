//! `ProtonBuilds`: which build runs which Heroic game. Gives the launcher its `proton` program
//! (`BuildChoice`), copies a prefix before another build changes it (`GameHooks`), and answers
//! the UIs (`ProtonControl`). Downloads happen in `work`.
//! Only for games set to `GE-Proton-latest` in Heroic; any other choice made there is respected.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lico_core::model::proton::{self, BuildVersion, Rules};
use lico_core::model::{Game, GameId};
use lico_core::services::{
    BuildDownload, BuildInfo, Clock, GameEvent, GameHooks, GameRepository, GoneBack, ProtonControl,
    ProtonStatus, ProtonView, SaveManager, edit_game,
};
use lico_core::{CoreError, CoreResult};

use super::copies::{PrefixCopies, last_build};
use super::running;
use super::source::BuildSource;
use super::stop::Stop;
use super::store::{BuildStore, identity};
use crate::heroic::library::{ATTR_CONFIG, ATTR_PLATFORM};
use crate::heroic::settings::GameSettings;

/// Heroic's name for "the newest build I downloaded".
const HEROIC_LATEST: &str = "GE-Proton-latest";
/// Windows files of the user in a prefix.
const USERS: &str = "pfx/drive_c/users";

/// `[proton]` settings, read again each time.
#[derive(Debug, Clone, Copy)]
pub struct ProtonSettings {
    pub auto: bool,
    /// Download and install while a game runs too.
    pub during_games: bool,
    pub rules: Rules,
    pub max_copy_bytes: u64,
}

/// What `ProtonBuilds` works with.
pub struct ProtonParts {
    pub store: BuildStore,
    pub copies: PrefixCopies,
    pub source: Box<dyn BuildSource>,
    pub games: Arc<dyn GameRepository>,
    pub saves: Arc<dyn SaveManager>,
    pub settings: Box<dyn Fn() -> ProtonSettings + Send + Sync>,
    pub clock: Arc<dyn Clock>,
    /// Told when a prefix is being copied (loading screen); `None` outside console mode.
    pub events: Option<Sender<GameEvent>>,
}

/// The builds and the games using them.
pub struct ProtonBuilds {
    pub(super) parts: ProtonParts,
    pub(super) stop: Stop,
    pub(super) download: Mutex<Option<BuildDownload>>,
    pub(super) waker: Mutex<Option<Sender<()>>>,
    listeners: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
    /// Build decided when the game being launched was prepared: a build installed in the
    /// meantime must not run on a prefix that was not copied for it.
    launching: Mutex<Option<(GameId, Option<Build>)>>,
}

/// A build able to run games.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Build {
    name: String,
    script: PathBuf,
}

/// Where a game lives, and Heroic's own build for it.
pub(super) struct Place {
    pub prefix: PathBuf,
    /// Heroic's `proton` program.
    script: PathBuf,
}

impl Place {
    /// Name and date of Heroic's build.
    pub fn heroic_build(&self) -> Option<(String, std::time::SystemTime)> {
        identity(self.script.parent()?)
    }
}

/// The `proton` program lico wants for a game.
pub trait BuildChoice: Send + Sync {
    /// `None` = the one of Heroic's settings.
    fn script(&self, game: &Game) -> Option<PathBuf>;
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An error whose text (shown to the user) says it all.
fn refused(why: &str) -> CoreError {
    CoreError::backend(why, why)
}

/// The place of a Heroic Windows game set to `GE-Proton-latest`; `None` for the others.
pub(super) fn place(game: &Game) -> Option<Place> {
    if game.attribute(ATTR_PLATFORM) != Some("windows") {
        return None;
    }
    let config = Path::new(game.attribute(ATTR_CONFIG)?);
    let settings = GameSettings::load(config, &game.external_id);
    let wine = &settings.wine_version;
    let prefix = settings.wine_prefix.trim();
    let latest = wine.kind == "proton" && wine.name == HEROIC_LATEST;
    (latest && !prefix.is_empty()).then(|| Place {
        prefix: prefix.trim_end_matches('/').into(),
        script: wine.bin.trim().into(),
    })
}

impl ProtonBuilds {
    pub fn new(parts: ProtonParts) -> Self {
        Self {
            parts,
            stop: Stop::new(running::game_runs),
            download: Mutex::default(),
            waker: Mutex::default(),
            listeners: Mutex::default(),
            launching: Mutex::default(),
        }
    }

    /// Reads again whether games stop the work; applies to a download under way.
    pub(super) fn read_during_games(&self) {
        let allowed = (self.parts.settings)().during_games;
        self.stop.allow_during_games(allowed);
    }

    pub(super) fn changed(&self) {
        lock(&self.listeners).iter().for_each(|l| l());
    }

    /// The build lico wants for `game`; `None` = Heroic's.
    fn wanted(&self, game: &Game, place: &Place) -> Option<Build> {
        if let Some(pin) = proton::pinned(game) {
            if let Some(build) = self.available(pin, place) {
                return Some(build);
            }
            tracing::warn!(game = %game.id, build = pin, "chosen Proton build missing for now");
        }
        if !(self.parts.settings)().auto {
            return None;
        }
        let name = self.parts.store.state().active?;
        let script = self.parts.store.script(&name)?;
        Some(Build { name, script })
    }

    /// The build `name`, from lico's folder or Heroic's.
    fn available(&self, name: &str, place: &Place) -> Option<Build> {
        let own = self.parts.store.script(name);
        let heroic = || {
            place
                .heroic_build()
                .filter(|(n, _)| n == name)
                .map(|_| place.script.clone())
        };
        own.or_else(heroic).map(|script| Build {
            name: name.to_owned(),
            script,
        })
    }

    /// Copies the prefix if `build` is about to change it. Failures are logged: the game
    /// starts anyway.
    fn protect(&self, game: &Game, place: &Place, build: &Build) {
        let copies = &self.parts.copies;
        if let Err(err) = copies.recover(&place.prefix) {
            tracing::error!(%err, game = %game.id, "cannot repair the prefix");
        }
        // Never used: nothing to protect.
        let Some(last) = last_build(&place.prefix) else {
            return;
        };
        let copy = copies.info(&place.prefix);
        if !proton::needs_copy(&last, &build.name, copy.as_ref().map(|c| c.as_rule())) {
            return;
        }
        tracing::info!(game = %game.id, from = last, to = build.name, "other Proton build: copying the prefix");
        if let Some(events) = &self.parts.events {
            let _ = events.send(GameEvent::CopyingPrefix(game.id.clone()));
        }
        let max = (self.parts.settings)().max_copy_bytes;
        match copies.make(&place.prefix, &last, &build.name, max) {
            Ok(()) => self.changed(),
            Err(err) => tracing::warn!(%err, game = %game.id, "prefix not copied"),
        }
    }

    fn info(&self, name: &str, folder: &Path) -> BuildInfo {
        let state = self.parts.store.state();
        BuildInfo {
            name: name.to_owned(),
            released: identity(folder).map(|(_, date)| date),
            recommended: state.active.as_deref() == Some(name),
            withdrawn: state.withdrawn.contains(name),
        }
    }

    fn own_info(&self, name: &str) -> BuildInfo {
        self.info(name, &self.parts.store.folder(name))
    }

    /// What must survive the exchange of a prefix, relative to it: the known saves of every
    /// game using it, or all the user's files when a game's saves are not known.
    fn kept(&self, prefix: &Path, sharing: &[Game]) -> Vec<PathBuf> {
        let mut kept = Vec::new();
        for game in sharing {
            let saves: Vec<PathBuf> = self
                .parts
                .saves
                .locations(game)
                .into_iter()
                .filter_map(|l| l.path.strip_prefix(prefix).ok().map(PathBuf::from))
                .collect();
            if saves.is_empty() {
                return vec![USERS.into()];
            }
            kept.extend(saves);
        }
        kept
    }

    /// Installed games using `prefix`.
    fn sharing(&self, prefix: &Path) -> CoreResult<Vec<Game>> {
        let mut games = self.parts.games.games()?;
        games.retain(|g| g.installed && place(g).is_some_and(|p| p.prefix == prefix));
        Ok(games)
    }

    fn game(&self, id: &GameId) -> CoreResult<(Game, Place)> {
        let game = self.parts.games.game(id)?;
        game.and_then(|g| place(&g).map(|p| (g, p)))
            .ok_or_else(|| refused(&format!("{id} does not use GE-Proton")))
    }
}

impl BuildChoice for ProtonBuilds {
    fn script(&self, game: &Game) -> Option<PathBuf> {
        let decided = lock(&self.launching)
            .as_ref()
            .filter(|(id, _)| *id == game.id)
            .map(|(_, build)| build.clone());
        let build = decided.unwrap_or_else(|| self.wanted(game, &place(game)?))?;
        tracing::info!(game = %game.id, build = build.name, "Proton build");
        Some(build.script)
    }
}

impl GameHooks for ProtonBuilds {
    fn before_launch(&self, game: &Game) {
        self.stop.set_game(true);
        let build = place(game).and_then(|place| {
            let build = self.wanted(game, &place)?;
            self.protect(game, &place, &build);
            Some(build)
        });
        *lock(&self.launching) = Some((game.id.clone(), build));
    }

    fn after_end(&self, _: &Game) {
        *lock(&self.launching) = None;
        self.stop.set_game(false);
        self.wake();
    }

    fn launch_failed(&self, game: &Game) {
        self.after_end(game);
    }
}

impl ProtonControl for ProtonBuilds {
    fn status(&self) -> ProtonStatus {
        let active = self.parts.store.state().active;
        ProtonStatus {
            recommended: active
                .filter(|name| self.parts.store.script(name).is_some())
                .map(|name| self.own_info(&name)),
            download: lock(&self.download).clone(),
        }
    }

    fn view(&self, game: &Game) -> Option<ProtonView> {
        let place = place(game)?;
        let status = self.status();
        let heroic = place.heroic_build();
        let heroic_info = |name: &str| {
            let folder = place.script.parent().unwrap_or(Path::new(""));
            self.info(name, folder)
        };
        let automatic = match status.recommended {
            Some(info) if (self.parts.settings)().auto => info,
            _ => heroic_info(heroic.as_ref().map_or(HEROIC_LATEST, |(n, _)| n)),
        };
        let mut builds: Vec<BuildInfo> = self
            .parts
            .store
            .installed()
            .iter()
            .map(|name| self.own_info(name))
            .collect();
        let pinned = proton::pinned(game).map(str::to_owned);
        for name in heroic.iter().map(|(n, _)| n).chain(&pinned) {
            if !builds.iter().any(|b| b.name == *name) {
                builds.push(heroic_info(name));
            }
        }
        // A pinned build that is not there has no date of its own.
        for build in &mut builds {
            if self.available(&build.name, &place).is_none() {
                build.released = None;
            }
        }
        builds.sort_by_key(|b| std::cmp::Reverse(BuildVersion::parse(&b.name)));
        let last = last_build(&place.prefix);
        let previous = self
            .parts
            .copies
            .info(&place.prefix)
            .map(|copy| copy.build)
            // After going back, the copy holds the newer build: not a "previous" one.
            .filter(|build| {
                let version = |name: &str| BuildVersion::parse(name);
                version(build).is_some() && version(build) < last.as_deref().and_then(version)
            });
        Some(ProtonView {
            automatic,
            builds,
            pinned,
            previous,
            download: status.download,
        })
    }

    fn choose(&self, game: &GameId, build: Option<&str>) -> CoreResult<()> {
        edit_game(self.parts.games.as_ref(), game, |g| {
            proton::set_pinned(g, build);
        })?;
        tracing::info!(%game, build, "Proton build chosen");
        self.wake();
        Ok(())
    }

    fn go_back(&self, game: &GameId) -> CoreResult<GoneBack> {
        let (_, place) = self.game(game)?;
        let prefix = &place.prefix;
        let copy = self
            .parts
            .copies
            .info(prefix)
            .ok_or_else(|| refused("no copy of this game"))?;
        if self.available(&copy.build, &place).is_none() {
            self.parts
                .store
                .update(|s| s.wanted = Some(copy.build.clone()));
            self.wake();
            return Ok(GoneBack::Downloading);
        }
        if running::uses_prefix(prefix) {
            return Err(refused("the game is running"));
        }
        let sharing = self.sharing(prefix)?;
        for g in &sharing {
            // One more safety: the exchange itself keeps the saves in place.
            if let Err(err) = self.parts.saves.snapshot_now(g) {
                tracing::warn!(%err, game = %g.id, "saves not versioned before going back");
            }
        }
        let last = last_build(prefix).unwrap_or_else(|| copy.before.clone());
        self.parts
            .copies
            .swap(prefix, &last, &self.kept(prefix, &sharing))
            .map_err(|e| CoreError::backend(e.to_string(), e))?;
        // A prefix belongs to one build: every game in it follows.
        for g in &sharing {
            self.choose(&g.id, Some(&copy.build))?;
        }
        self.parts.store.update(|s| {
            s.wanted.take_if(|w| *w == copy.build);
        });
        tracing::info!(%game, from = last, to = copy.build, "back to the previous Proton build");
        self.changed();
        Ok(GoneBack::Done)
    }

    fn wake(&self) {
        self.read_during_games();
        if let Some(waker) = lock(&self.waker).as_ref() {
            let _ = waker.send(());
        }
    }

    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>) {
        lock(&self.listeners).push(listener);
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
