//! Keeps a local copy of the Ludusavi manifest (`<cache>/ludusavi/manifest.yaml`, downloaded
//! again only when older than the configured age) and the per-game rules in the repository up to
//! date: a game is matched again only when the manifest changed or it was never matched.
//! Runs once in a background thread at start; the download goes through `ManifestFetcher`.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lico_core::model::Game;
use lico_core::services::SaveRepository;

use crate::manifest::Manifest;

/// Downloads the manifest (implemented by the app with `curl`).
pub trait ManifestFetcher: Send + Sync {
    /// The manifest text.
    fn fetch(&self) -> Result<String, String>;
}

/// The local copy and when it was last checked.
pub struct ManifestFiles {
    pub dir: PathBuf,
}

/// Saved next to the copy: content version and last download time.
#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    version: String,
    checked: SystemTime,
}

/// What `update` did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct UpdateReport {
    /// A new copy was downloaded.
    pub downloaded: bool,
    /// Games matched again.
    pub matched: usize,
}

impl ManifestFiles {
    fn manifest(&self) -> PathBuf {
        self.dir.join("manifest.yaml")
    }

    fn state_file(&self) -> PathBuf {
        self.dir.join("manifest.state")
    }

    fn state(&self) -> Option<State> {
        let text = std::fs::read_to_string(self.state_file()).ok()?;
        let mut lines = text.lines();
        let version = lines.next()?.trim().to_owned();
        let secs = lines.next()?.trim().parse::<u64>().ok()?;
        (!version.is_empty() && self.manifest().exists()).then(|| State {
            version,
            checked: UNIX_EPOCH + Duration::from_secs(secs),
        })
    }

    fn write_state(&self, state: &State) -> std::io::Result<()> {
        let secs = state
            .checked
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        std::fs::write(self.state_file(), format!("{}\n{secs}\n", state.version))
    }

    fn store(&self, text: &str, state: &State) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("manifest.yaml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, self.manifest())?;
        self.write_state(state)
    }
}

/// Content version: FNV-1a hash of the text (no extra crate), so an identical download changes
/// nothing.
fn version_of(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Downloads the manifest if the copy is missing or older than `max_age`, then matches the games
/// whose rules come from another version (or were never matched).
pub fn update(
    files: &ManifestFiles,
    fetcher: &dyn ManifestFetcher,
    repo: &dyn SaveRepository,
    games: &[Game],
    now: SystemTime,
    max_age: Duration,
) -> UpdateReport {
    let mut report = UpdateReport::default();
    let mut state = files.state();
    let mut loaded: Option<Manifest> = None;
    let stale = state
        .as_ref()
        .is_none_or(|s| now.duration_since(s.checked).unwrap_or_default() >= max_age);
    if stale {
        match fetcher.fetch() {
            Ok(text) => match Manifest::parse(&text) {
                Ok(manifest) if !manifest.is_empty() => {
                    let new = State {
                        version: version_of(&text),
                        checked: now,
                    };
                    match files.store(&text, &new) {
                        Ok(()) => {
                            tracing::info!(entries = manifest.len(), "save manifest downloaded");
                            report.downloaded = true;
                            loaded = Some(manifest);
                            state = Some(new);
                        }
                        Err(err) => tracing::warn!(%err, "cannot keep the save manifest"),
                    }
                }
                Ok(_) => tracing::warn!("downloaded save manifest is empty: kept the old one"),
                Err(err) => tracing::warn!(%err, "downloaded save manifest is broken"),
            },
            // Offline: try again at the next start.
            Err(err) => tracing::warn!(err, "cannot download the save manifest"),
        }
    }
    let Some(state) = state else {
        return report;
    };
    let versions = repo.manifest_versions().unwrap_or_else(|err| {
        tracing::warn!(%err, "cannot read manifest match state");
        Default::default()
    });
    let pending: Vec<&Game> = games
        .iter()
        .filter(|g| versions.get(&g.id) != Some(&state.version))
        .collect();
    if pending.is_empty() {
        return report;
    }
    let manifest = match loaded {
        Some(m) => m,
        None => {
            let parsed = std::fs::read_to_string(files.manifest())
                .map_err(|e| e.to_string())
                .and_then(|t| Manifest::parse(&t).map_err(|e| e.to_string()));
            match parsed {
                Ok(m) => m,
                Err(err) => {
                    tracing::warn!(err, "cannot read the save manifest copy");
                    return report;
                }
            }
        }
    };
    let mut found = 0;
    for game in pending {
        let rules = manifest.rules(game);
        found += usize::from(!rules.is_empty());
        match repo.set_manifest_rules(&game.id, &state.version, &rules) {
            Ok(()) => report.matched += 1,
            Err(err) => tracing::warn!(%err, game = %game.id, "cannot store save rules"),
        }
    }
    tracing::info!(
        games = report.matched,
        with_rules = found,
        "save rules matched from the manifest"
    );
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::SourceId;
    use lico_core::testing::MemoryRepos;
    use std::sync::Mutex;

    struct Fetcher {
        text: Result<String, String>,
        calls: Mutex<usize>,
    }

    impl ManifestFetcher for Fetcher {
        fn fetch(&self) -> Result<String, String> {
            *self.calls.lock().unwrap() += 1;
            self.text.clone()
        }
    }

    fn fetcher(text: Result<&str, &str>) -> Fetcher {
        Fetcher {
            text: text.map(str::to_owned).map_err(str::to_owned),
            calls: Mutex::new(0),
        }
    }

    const V1: &str = "Celeste:\n  files:\n    <base>/Saves: {}\n";
    const V2: &str = "Celeste:\n  files:\n    <base>/Saves2: {}\n";
    const WEEK: Duration = Duration::from_secs(7 * 86_400);

    fn at(days: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_000_000 + days * 86_400)
    }

    #[test]
    fn downloads_when_stale_and_matches_only_what_changed() {
        let dir = tempfile::tempdir().unwrap();
        let files = ManifestFiles {
            dir: dir.path().join("ludusavi"),
        };
        let repo = MemoryRepos::default();
        let celeste = Game::new(SourceId::NATIVE, "c", "Celeste");
        let other = Game::new(SourceId::NATIVE, "o", "Other");
        let games = vec![celeste.clone(), other.clone()];

        let f1 = fetcher(Ok(V1));
        let report = update(&files, &f1, &repo, &games, at(0), WEEK);
        assert_eq!(
            report,
            UpdateReport {
                downloaded: true,
                matched: 2
            }
        );
        assert_eq!(
            repo.manifest_rules(&celeste.id).unwrap()[0].path,
            "<base>/Saves"
        );
        assert!(repo.manifest_rules(&other.id).unwrap().is_empty());

        // Fresh copy: no download, nothing to match.
        let f2 = fetcher(Ok(V2));
        assert_eq!(
            update(&files, &f2, &repo, &games, at(3), WEEK),
            UpdateReport::default()
        );
        assert_eq!(*f2.calls.lock().unwrap(), 0);

        // A new game is matched from the local copy.
        let mut more = games.clone();
        more.push(Game::new(SourceId::NATIVE, "n", "New"));
        assert_eq!(update(&files, &f2, &repo, &more, at(4), WEEK).matched, 1);

        // A week later: new content, every game matched again.
        let report = update(&files, &f2, &repo, &more, at(8), WEEK);
        assert_eq!(
            report,
            UpdateReport {
                downloaded: true,
                matched: 3
            }
        );
        assert_eq!(
            repo.manifest_rules(&celeste.id).unwrap()[0].path,
            "<base>/Saves2"
        );
    }

    #[test]
    fn offline_or_broken_downloads_keep_the_old_copy() {
        let dir = tempfile::tempdir().unwrap();
        let files = ManifestFiles {
            dir: dir.path().to_path_buf(),
        };
        let repo = MemoryRepos::default();
        let games = vec![Game::new(SourceId::NATIVE, "c", "Celeste")];
        // Nothing yet and offline: nothing happens.
        let offline = fetcher(Err("no network"));
        assert_eq!(
            update(&files, &offline, &repo, &games, at(0), WEEK),
            UpdateReport::default()
        );
        update(&files, &fetcher(Ok(V1)), &repo, &games, at(0), WEEK);
        for bad in [
            fetcher(Err("no network")),
            fetcher(Ok("a: [b")),
            fetcher(Ok("x: 1\n")),
        ] {
            let report = update(&files, &bad, &repo, &games, at(10), WEEK);
            assert!(!report.downloaded);
        }
        assert_eq!(
            repo.manifest_rules(&games[0].id).unwrap()[0].path,
            "<base>/Saves"
        );
    }
}
