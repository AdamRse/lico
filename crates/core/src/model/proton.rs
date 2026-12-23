//! Which GE-Proton build lico uses: names and versions, the releases that can be trusted
//! (`Release`, `withdrawn`), when to change (`next_build`), when a prefix must be copied first
//! (`needs_copy`), and which builds can go (`unused`). Pure: the date is always passed in.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use super::Game;

/// Keys of `Game::attributes`.
pub mod attr {
    /// Build chosen by the user for this game (absent = automatic).
    pub const BUILD: &str = "proton_build";
}

/// Version of a build, from its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BuildVersion {
    pub major: u32,
    pub minor: u32,
}

impl BuildVersion {
    /// Reads `GE-Proton11-19`. Strict: names also become folder names and URLs.
    pub fn parse(name: &str) -> Option<Self> {
        let number = |text: &str| -> Option<u32> {
            let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| text.parse().ok()).flatten()
        };
        let (major, minor) = name.strip_prefix("GE-Proton")?.split_once('-')?;
        Some(Self {
            major: number(major)?,
            minor: number(minor)?,
        })
    }
}

/// Files of a release for this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    /// Where its SHA-512 is published.
    pub checksum_url: String,
    /// Bytes to download.
    pub size: u64,
}

/// A published build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub name: String,
    pub published: SystemTime,
    /// Neither a draft nor a preview.
    pub stable: bool,
    /// Its author says not to use it.
    pub withdrawn: bool,
    pub asset: Option<Asset>,
}

/// When lico changes builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// Younger releases are ignored: problems are usually found in the first days.
    pub min_age: Duration,
    /// Time between two changes (each one can make games rebuild their shaders).
    pub change_every: Duration,
}

/// Whether release notes tell not to use the build: "do not use" as a whole advice, not
/// "do not use this option with…".
pub fn withdrawn(notes: &str) -> bool {
    let notes = notes.to_lowercase().replace('’', "'");
    ["do not use", "don't use"].iter().any(|advice| {
        notes.match_indices(advice).any(|(at, found)| {
            let rest = notes[at + found.len()..].trim_start_matches([' ', '*', '_']);
            let rest = ["this", "it"]
                .iter()
                .find_map(|w| rest.strip_prefix(w))
                .map_or(rest, |r| r.trim_start());
            let rest = ["version", "release", "build"]
                .iter()
                .find_map(|w| rest.strip_prefix(w))
                .unwrap_or(rest);
            rest.trim_start_matches(['*', '_'])
                .chars()
                .next()
                .is_none_or(|c| ".,;:!)\r\n".contains(c))
        })
    })
}

/// The build to change to, if any. `current`: the build in use and since when.
pub fn next_build<'a>(
    releases: &'a [Release],
    current: Option<(&str, SystemTime)>,
    rules: Rules,
    now: SystemTime,
) -> Option<&'a Release> {
    let elapsed = |since: SystemTime| now.duration_since(since).unwrap_or_default();
    let best = releases
        .iter()
        .filter(|r| r.stable && !r.withdrawn && r.asset.is_some())
        .filter(|r| elapsed(r.published) >= rules.min_age)
        .filter_map(|r| BuildVersion::parse(&r.name).map(|v| (v, r)))
        .max_by_key(|(version, _)| *version)?;
    let Some((name, since)) = current else {
        return Some(best.1);
    };
    if releases.iter().any(|r| r.name == name && r.withdrawn) {
        return Some(best.1);
    }
    let newer = BuildVersion::parse(name).is_none_or(|v| best.0 > v);
    (newer && elapsed(since) >= rules.change_every).then_some(best.1)
}

/// What is known about the copy of a prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyOf<'a> {
    /// Build the prefix was used with when copied.
    pub build: &'a str,
    /// Build it was copied for.
    pub before: &'a str,
}

/// Whether a prefix last used with `last` must be copied before `next` runs on it.
pub fn needs_copy(last: &str, next: &str, copy: Option<CopyOf>) -> bool {
    if last == next {
        return false;
    }
    let Some(copy) = copy else { return true };
    // Going down to the build of the copy: the copy is the clean one, keep it.
    let down = BuildVersion::parse(next) < BuildVersion::parse(last);
    if copy.build == next && down {
        return false;
    }
    // Heroic itself put the older build back in between.
    !(copy.build == last && copy.before == next)
}

/// Installed builds nobody needs any more.
pub fn unused(installed: &[String], needed: &BTreeSet<String>) -> Vec<String> {
    installed
        .iter()
        .filter(|name| !needed.contains(*name))
        .cloned()
        .collect()
}

/// The build the user chose for `game` (`None` = automatic).
pub fn pinned(game: &Game) -> Option<&str> {
    game.attribute(attr::BUILD)
}

/// Sets the build of `game` (`None` = automatic).
pub fn set_pinned(game: &mut Game, build: Option<&str>) {
    match build {
        Some(b) => game.attributes.insert(attr::BUILD.into(), b.into()),
        None => game.attributes.remove(attr::BUILD),
    };
}

#[cfg(test)]
#[path = "proton_tests.rs"]
mod tests;
