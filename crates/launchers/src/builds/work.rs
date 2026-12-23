//! What the `lico-proton` thread does (`ProtonBuilds::work`): looks for a newer build once a
//! day, downloads and installs it, makes it the automatic one, fetches builds chosen for a game
//! that are missing, removes the ones no game needs. Lowest priority; sleeps the rest of the
//! time and puts everything down while a game runs, unless `[proton] during_games` is on (then
//! only removals wait).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use lico_core::model::proton::{self, Release};
use lico_core::model::{Game, NativeGame, SourceId};
use lico_core::services::BuildDownload;

use super::copies::SPARE_BYTES;
use super::install::{self, DOWNLOADS, archive_name};
use super::manager::{ProtonBuilds, lock, place};
use super::stop::Failure;
use super::store::{seconds, time};
use super::tree;

/// Lets the UI start first.
const FIRST_LOOK: Duration = Duration::from_secs(20);
const DAY: Duration = Duration::from_secs(86_400);
/// After a failure (offline, disk full...).
const RETRY: Duration = Duration::from_secs(3_600);
/// After making room for a game started without lico (the others wake the thread).
const GAME_OVER_CHECK: Duration = Duration::from_secs(600);
/// Room an unpacked build takes, compared to its download (2.7 times for 11-19).
const UNPACKED: u64 = 3;

/// Keeps the thread alive; dropping it puts the work down.
pub struct ProtonWorker(Arc<ProtonBuilds>);

impl Drop for ProtonWorker {
    fn drop(&mut self) {
        self.0.stop.close();
        // Ends the wait of the thread.
        lock(&self.0.waker).take();
    }
}

impl ProtonWorker {
    /// Starts the thread.
    pub fn start(builds: Arc<ProtonBuilds>) -> std::io::Result<Self> {
        let (waker, wakes) = mpsc::channel();
        *lock(&builds.waker) = Some(waker);
        let mine = Arc::clone(&builds);
        std::thread::Builder::new()
            .name("lico-proton".into())
            .spawn(move || {
                // On Linux this is the thread's own priority; `curl` inherits it.
                if let Err(err) = rustix::process::setpriority_process(None, 19) {
                    tracing::debug!(%err, "Proton thread at normal priority");
                }
                mine.run(&wakes);
            })?;
        Ok(Self(builds))
    }
}

impl ProtonBuilds {
    fn run(&self, wakes: &Receiver<()>) {
        let mut wait = FIRST_LOOK;
        loop {
            if wakes.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
            // One look covers every request already waiting.
            while wakes.try_recv().is_ok() {}
            self.read_during_games();
            let result = if self.stop.asked() {
                Err(Failure::Stopped)
            } else {
                self.work()
            };
            self.show_download(None);
            wait = match result {
                Ok(()) => self.next_look(),
                Err(Failure::Stopped) => GAME_OVER_CHECK,
                Err(Failure::Failed(err)) => {
                    tracing::warn!(err, "Proton builds: trying again later");
                    RETRY
                }
            };
        }
    }

    /// Time until the next daily check.
    fn next_look(&self) -> Duration {
        let last = time(self.parts.store.state().last_check);
        let since = self
            .parts
            .clock
            .now()
            .duration_since(last)
            .unwrap_or_default();
        DAY.saturating_sub(since).max(Duration::from_secs(60))
    }

    /// Everything there is to do now. One failure does not prevent the rest.
    pub(super) fn work(&self) -> Result<(), Failure> {
        let store = &self.parts.store;
        let auto = (self.parts.settings)().auto;
        let games = self
            .parts
            .games
            .games()
            .map_err(|e| Failure::new("library", e))?;
        let missing = self.missing(&games);
        let state = store.state();
        let kept: Vec<String> = missing.iter().cloned().chain(state.candidate).collect();
        install::clean(store, &kept);
        // A game being launched may be having its prefix copied.
        if !self.stop.game_runs() {
            self.parts.copies.clean();
        }

        let mut result = Ok(());
        let mut note = |done: Result<(), Failure>| match done {
            Err(Failure::Stopped) => Err(Failure::Stopped),
            Err(failed) => {
                result = Err(failed);
                Ok(())
            }
            Ok(()) => Ok(()),
        };
        for name in missing {
            note(self.fetch(&name, false))?;
        }
        if auto {
            note(self.update())?;
        } else {
            store.update(|s| (s.active, s.previous, s.candidate) = (None, None, None));
        }
        self.prune(&games);
        result
    }

    /// The daily check, then the installation of the build it chose.
    fn update(&self) -> Result<(), Failure> {
        let store = &self.parts.store;
        let now = self.parts.clock.now();
        let state = store.state();
        // A last check in the future: the clock was wrong.
        let recent = now
            .duration_since(time(state.last_check))
            .is_ok_and(|elapsed| elapsed < DAY);
        if !recent {
            self.check(&self.parts.source.releases()?);
        }
        let Some(name) = store.state().candidate else {
            return Ok(());
        };
        if store.script(&name).is_none() {
            self.fetch(&name, true)?;
        }
        if self.stop.asked() {
            return Err(Failure::Stopped);
        }
        store.update(|s| {
            s.previous = s.active.replace(name.clone());
            s.active_since = seconds(now);
            s.candidate = None;
        });
        tracing::info!(build = name, "new Proton build for automatic games");
        self.changed();
        Ok(())
    }

    /// Decides from the published releases.
    fn check(&self, releases: &[Release]) {
        let store = &self.parts.store;
        let now = self.parts.clock.now();
        let state = store.state();
        let current = state
            .active
            .as_deref()
            .filter(|name| store.script(name).is_some())
            .map(|name| (name, time(state.active_since)));
        let rules = (self.parts.settings)().rules;
        let next = proton::next_build(releases, current, rules, now).map(|r| r.name.clone());
        tracing::info!(current = state.active, next, "Proton releases checked");
        store.update(|s| {
            s.last_check = seconds(now);
            s.candidate = next.filter(|n| s.active.as_ref() != Some(n) || current.is_none());
            for r in releases {
                if r.withdrawn {
                    s.withdrawn.insert(r.name.clone());
                } else {
                    s.withdrawn.remove(&r.name);
                }
            }
        });
    }

    /// Downloads and installs `name`. `trusted_only`: gives up if it was withdrawn since.
    fn fetch(&self, name: &str, trusted_only: bool) -> Result<(), Failure> {
        let store = &self.parts.store;
        let source = &self.parts.source;
        let release = source.release(name)?;
        if trusted_only && release.withdrawn {
            store.update(|s| {
                s.candidate = None;
                s.withdrawn.insert(name.to_owned());
            });
            return Err(Failure::Failed(format!("{name}: withdrawn by its author")));
        }
        let asset = release
            .asset
            .ok_or_else(|| Failure::Failed(format!("{name}: no file for this PC")))?;
        let downloads = store.dir.join(DOWNLOADS);
        std::fs::create_dir_all(&downloads).map_err(|e| Failure::new(name, e))?;
        let archive = downloads.join(archive_name(name));
        let present = std::fs::metadata(&archive).map_or(0, |m| m.len());
        let needed = asset.size.saturating_mul(UNPACKED + 1) - present.min(asset.size);
        let free = tree::free_space(&store.dir).map_err(|e| Failure::new(name, e))?;
        if free < needed.saturating_add(SPARE_BYTES) {
            return Err(Failure::Failed(format!(
                "{name}: not enough room on the disk ({} MB free)",
                free >> 20
            )));
        }
        tracing::info!(
            build = name,
            mb = asset.size >> 20,
            "downloading a Proton build"
        );
        let checksums = source.text(&asset.checksum_url)?;
        source.download(&asset, &archive, &self.stop, &mut |done| {
            // 100 is kept for unpacking.
            let percent = done.saturating_mul(100) / asset.size.max(1);
            self.show_progress(name, u8::try_from(percent).unwrap_or(99).min(99));
        })?;
        self.show_progress(name, 100);
        install::install(store, name, &archive, &checksums, &self.stop)?;
        if let Err(err) = tree::remove(&archive) {
            tracing::warn!(%err, "cannot remove a Proton download");
        }
        tracing::info!(build = name, "Proton build installed");
        self.show_download(None);
        Ok(())
    }

    fn show_progress(&self, name: &str, percent: u8) {
        self.show_download(Some(BuildDownload {
            name: name.to_owned(),
            percent,
        }));
    }

    fn show_download(&self, download: Option<BuildDownload>) {
        let mut shown = lock(&self.download);
        if *shown != download {
            *shown = download;
            drop(shown);
            self.changed();
        }
    }

    /// Builds asked for that are neither here nor in Heroic's folder.
    fn missing(&self, games: &[Game]) -> BTreeSet<String> {
        let store = &self.parts.store;
        let pinned = games.iter().filter(|g| g.installed).filter_map(|g| {
            let name = proton::pinned(g)?;
            let heroic = place(g)?.heroic_build();
            (heroic.is_none_or(|(n, _)| n != name)).then(|| name.to_owned())
        });
        pinned
            .chain(store.state().wanted)
            .filter(|name| proton::BuildVersion::parse(name).is_some())
            .filter(|name| store.script(name).is_none())
            .collect()
    }

    /// Removes the builds no game needs.
    fn prune(&self, games: &[Game]) {
        let store = &self.parts.store;
        let state = store.state();
        let mut needed: BTreeSet<String> =
            [state.active, state.previous, state.candidate, state.wanted]
                .into_iter()
                .flatten()
                .collect();
        for game in games.iter().filter(|g| g.installed) {
            needed.extend(proton::pinned(game).map(str::to_owned));
            // Store-less games run one of lico's builds by its path.
            if game.source == SourceId::NATIVE
                && let Some(path) = NativeGame::from_game(game).runner_path
            {
                needed.extend(store.owner(Path::new(&path)));
            }
        }
        for name in proton::unused(&store.installed(), &needed) {
            // The game running may use it, even if nothing asks for it any more.
            if self.stop.asked() || self.stop.game_runs() {
                return;
            }
            tracing::info!(build = name, "Proton build removed: no game needs it");
            if let Err(err) = tree::remove(&store.folder(&name)) {
                tracing::warn!(%err, build = name, "cannot remove a Proton build");
            }
            self.changed();
        }
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
