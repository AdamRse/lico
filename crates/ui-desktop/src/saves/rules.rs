//! Rules of the saves lists: title search, the user's list after adding a path, files grouped by
//! folder. Pure (no Slint, no I/O).

use std::path::{Path, PathBuf};

use lico_core::model::{Game, SaveLocation};

/// Indexes of the games whose title contains `query` (any case), at most `limit`, and whether
/// more matched.
pub fn matching(games: &[Game], query: &str, limit: usize) -> (Vec<usize>, bool) {
    let query = query.trim().to_lowercase();
    let mut found = games
        .iter()
        .enumerate()
        .filter(|(_, g)| query.is_empty() || g.title.to_lowercase().contains(&query))
        .map(|(i, _)| i);
    let rows: Vec<usize> = found.by_ref().take(limit).collect();
    let more = found.next().is_some();
    (rows, more)
}

/// The user's list after adding `path`: the first correction starts from what was shown, so
/// right automatic locations are kept and only wrong ones need removing.
pub fn with_added(manual: &[PathBuf], shown: &[PathBuf], path: PathBuf) -> Vec<PathBuf> {
    let mut paths = if manual.is_empty() {
        shown.to_vec()
    } else {
        manual.to_vec()
    };
    if !paths.contains(&path) {
        paths.push(path);
    }
    paths
}

/// Files found by the same locator in the same folder, from `GROUP_FROM` on, shown as that
/// folder with a file count (a game may keep dozens of save files side by side).
const GROUP_FROM: usize = 3;

/// Display lines: `(location, files)`, `files` > 0 for a folder standing for its files.
pub fn grouped(locations: &[SaveLocation]) -> Vec<(SaveLocation, usize)> {
    let key = |l: &SaveLocation| (l.path.parent().map(Path::to_path_buf), l.origin);
    let mut lines: Vec<(SaveLocation, usize)> = Vec::new();
    for loc in locations {
        let siblings = locations.iter().filter(|o| key(o) == key(loc)).count();
        match loc.path.parent() {
            Some(parent) if siblings >= GROUP_FROM => {
                let folder = SaveLocation {
                    path: parent.to_path_buf(),
                    origin: loc.origin,
                };
                if !lines.iter().any(|(l, n)| *n > 0 && *l == folder) {
                    lines.push((folder, siblings));
                }
            }
            _ => lines.push((loc.clone(), 0)),
        }
    }
    lines
}

/// Folder the file dialog opens in: a location's parent (its own folder may be the one to fix).
pub fn start_dir(path: &Path) -> PathBuf {
    path.parent().map(Path::to_path_buf).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::{SaveOrigin, SourceId};

    fn games(titles: &[&str]) -> Vec<Game> {
        titles
            .iter()
            .enumerate()
            .map(|(i, t)| Game::new(SourceId::NATIVE, i.to_string(), *t))
            .collect()
    }

    #[test]
    fn search_ignores_case_and_is_capped() {
        let list = games(&["Hades", "hades II", "Celeste", "Shadow"]);
        assert_eq!(matching(&list, " HADES", 10), (vec![0, 1], false));
        assert_eq!(matching(&list, "", 2), (vec![0, 1], true));
        assert_eq!(matching(&list, "zzz", 5), (vec![], false));
    }

    #[test]
    fn many_files_of_one_folder_make_one_line() {
        let loc = |p: &str| SaveLocation {
            path: PathBuf::from(p),
            origin: SaveOrigin::Manifest,
        };
        let list = [loc("/s/1.sav"), loc("/c"), loc("/s/2.sav"), loc("/s/3.sav")];
        assert_eq!(grouped(&list), [(loc("/s"), 3), (loc("/c"), 0)]);
        assert_eq!(
            grouped(&list[..3]),
            [(loc("/s/1.sav"), 0), (loc("/c"), 0), (loc("/s/2.sav"), 0)]
        );
    }

    #[test]
    fn first_added_path_keeps_the_shown_ones() {
        let shown = vec![PathBuf::from("/a")];
        assert_eq!(
            with_added(&[], &shown, PathBuf::from("/b")),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        let manual = vec![PathBuf::from("/m")];
        assert_eq!(
            with_added(&manual, &shown, PathBuf::from("/m")),
            [PathBuf::from("/m")]
        );
    }
}
