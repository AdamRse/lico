//! Shared by the tests of `manager` and `work`: a Heroic folder with games and prefixes, a fake
//! build source serving real small archives, saves known or not.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use flate2::Compression;
use flate2::write::GzEncoder;
use lico_core::CoreResult;
use lico_core::model::proton::{Asset, Release, Rules};
use lico_core::model::{
    Game, GameId, SaveLocation, SaveOrigin, SaveVersion, SnapshotKind, SourceId,
};
use lico_core::services::{GameEvent, GameRepository, SaveManager};
use lico_core::testing::{FixedClock, MemoryRepos};
use sha2::{Digest, Sha512};

use super::copies::PrefixCopies;
use super::manager::{ProtonBuilds, ProtonParts, ProtonSettings};
use super::source::BuildSource;
use super::stop::{Failure, Stop};
use super::store::{BuildStore, fake_build, time};
use crate::heroic::library::{ATTR_CONFIG, ATTR_PLATFORM};

pub const HEROIC: &str = "GE-Proton10-34";
pub const DAY: u64 = 86_400;
/// 2026-12-23.
pub const TODAY: u64 = 1_797_984_000;

/// Releases by name, and what was asked.
#[derive(Default)]
pub struct FakeSource {
    pub releases: Mutex<BTreeMap<String, Release>>,
    pub calls: Mutex<Vec<String>>,
}

fn archive(name: &str) -> Vec<u8> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    let version = format!("1797275376 {name}\n");
    for (file, content) in [("proton", "#!"), ("version", version.as_str())] {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o755);
        let path = format!("{name}-x86_64/{file}");
        tar.append_data(&mut header, path, content.as_bytes())
            .unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

impl FakeSource {
    /// Publishes `name`, `age` days before today.
    pub fn publish(&self, name: &str, age: u64) {
        let release = Release {
            name: name.into(),
            published: time(TODAY - age * DAY),
            stable: true,
            withdrawn: false,
            asset: Some(Asset {
                url: name.into(),
                checksum_url: name.into(),
                size: archive(name).len() as u64,
            }),
        };
        self.releases.lock().unwrap().insert(name.into(), release);
    }

    pub fn withdraw(&self, name: &str) {
        let mut releases = self.releases.lock().unwrap();
        releases.get_mut(name).unwrap().withdrawn = true;
    }

    /// Requests since the last call.
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }

    fn log(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

impl BuildSource for Arc<FakeSource> {
    fn releases(&self) -> Result<Vec<Release>, Failure> {
        self.log("list".into());
        let all = self.releases.lock().unwrap();
        if all.is_empty() {
            return Err(Failure::Failed("offline".into()));
        }
        Ok(all.values().cloned().collect())
    }

    fn release(&self, name: &str) -> Result<Release, Failure> {
        let all = self.releases.lock().unwrap();
        all.get(name)
            .cloned()
            .ok_or_else(|| Failure::Failed("404".into()))
    }

    fn text(&self, url: &str) -> Result<String, Failure> {
        let hash = Sha512::digest(archive(url));
        Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn download(
        &self,
        asset: &Asset,
        file: &Path,
        stop: &Stop,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Failure> {
        self.log(asset.url.clone());
        if stop.asked() {
            return Err(Failure::Stopped);
        }
        std::fs::write(file, archive(&asset.url)).unwrap();
        progress(asset.size);
        Ok(())
    }
}

/// Saves found at the same place of every game, if any.
pub struct FakeSaves(pub Option<PathBuf>);

impl SaveManager for FakeSaves {
    fn locations(&self, _: &Game) -> Vec<SaveLocation> {
        let found = self.0.iter().map(|path| SaveLocation {
            path: path.clone(),
            origin: SaveOrigin::Manual,
        });
        found.collect()
    }
    fn manual_paths(&self, _: &GameId) -> CoreResult<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn set_manual_paths(&self, _: &GameId, _: &[PathBuf]) -> CoreResult<()> {
        Ok(())
    }
    fn versions(&self, _: &GameId) -> CoreResult<Vec<SaveVersion>> {
        Ok(Vec::new())
    }
    fn snapshot_now(&self, _: &Game) -> CoreResult<SnapshotKind> {
        Ok(SnapshotKind::NoSaves)
    }
    fn restore(&self, _: &Game, _: &SaveVersion) -> CoreResult<()> {
        Ok(())
    }
    fn delete_version(&self, _: &SaveVersion) -> CoreResult<()> {
        Ok(())
    }
    fn versions_folder(&self, _: &GameId) -> PathBuf {
        PathBuf::new()
    }
    fn describe_versions(&self, _: &GameId) -> CoreResult<()> {
        Ok(())
    }
    fn import_versions(&self, _: &Game) -> CoreResult<usize> {
        Ok(0)
    }
}

pub struct Setup {
    pub root: tempfile::TempDir,
    pub builds: ProtonBuilds,
    pub source: Arc<FakeSource>,
    pub repos: Arc<MemoryRepos>,
    pub clock: Arc<FixedClock>,
    pub auto: Arc<Mutex<bool>>,
    pub during_games: Arc<Mutex<bool>>,
    pub events: Receiver<GameEvent>,
}

/// A Heroic folder whose `GE-Proton-latest` is 10-34. `save`: where games save, in the root.
pub fn setup(save: Option<&str>) -> Setup {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_owned();
    fake_build(&path.join("heroic/GE-Proton-latest"), HEROIC);
    let source = Arc::new(FakeSource::default());
    let repos = Arc::new(MemoryRepos::default());
    let clock = Arc::new(FixedClock::at(TODAY));
    let auto = Arc::new(Mutex::new(true));
    let (sender, events) = mpsc::channel();
    let on = Arc::clone(&auto);
    let during_games = Arc::new(Mutex::new(false));
    let during = Arc::clone(&during_games);
    let mut builds = ProtonBuilds::new(ProtonParts {
        store: BuildStore::open(path.join("data/proton")),
        copies: PrefixCopies {
            dir: path.join("data/prefix-copies"),
        },
        source: Box::new(Arc::clone(&source)),
        games: repos.clone(),
        saves: Arc::new(FakeSaves(save.map(|s| path.join(s)))),
        settings: Box::new(move || ProtonSettings {
            auto: *on.lock().unwrap(),
            during_games: *during.lock().unwrap(),
            rules: Rules {
                min_age: Duration::from_secs(7 * DAY),
                change_every: Duration::from_secs(30 * DAY),
            },
            max_copy_bytes: 1 << 20,
        }),
        clock: clock.clone(),
        events: Some(sender),
    });
    // The real one looks at this PC's games.
    builds.stop = Stop::default();
    Setup {
        root,
        builds,
        source,
        repos,
        clock,
        auto,
        during_games,
        events,
    }
}

impl Setup {
    /// Adds a Heroic Windows game set to the build `chosen`, in the prefix folder `prefix`.
    pub fn game(&self, app: &str, chosen: &str, prefix: &str) -> Game {
        let heroic = self.root.path().join("heroic");
        std::fs::create_dir_all(heroic.join("GamesConfig")).unwrap();
        let settings = serde_json::json!({ app: {
            "winePrefix": self.root.path().join(prefix),
            "wineVersion": {
                "type": "proton", "name": chosen, "bin": heroic.join(chosen).join("proton"),
            },
        }});
        let file = heroic.join("GamesConfig").join(format!("{app}.json"));
        std::fs::write(file, settings.to_string()).unwrap();
        let mut game = Game::new(SourceId::GOG, app, app);
        let config = heroic.to_string_lossy().into_owned();
        game.attributes.insert(ATTR_CONFIG.into(), config);
        game.attributes
            .insert(ATTR_PLATFORM.into(), "windows".into());
        self.repos.upsert_game(&game).unwrap();
        game
    }

    pub fn write(&self, rel: &str, content: &str) {
        let file = self.root.path().join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root.path().join(rel)).unwrap()
    }

    /// `game` as stored now.
    pub fn stored(&self, game: &Game) -> Game {
        self.repos.game(&game.id).unwrap().unwrap()
    }

    /// Installs `name` as the automatic build.
    pub fn activate(&self, name: &str) {
        let store = &self.builds.parts.store;
        fake_build(&store.folder(name), name);
        store.update(|s| {
            s.previous = s.active.replace(name.into());
            s.active_since = TODAY;
            s.last_check = TODAY;
        });
    }
}
