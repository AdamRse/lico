//! What the file chosen by the user leads to (`find`): GOG's installer of the game
//! (`setup_<name>_<version>_(<build>).exe`) with its add-ons, whichever file of the download was
//! chosen, an archive, or another program (see `program`); and the check that every file of an installer is there and whole
//! (`check_parts`). Read-only; must not run anything.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use lico_core::model::programs::letters;
use lico_core::model::release::{ReleaseName, installer_stem};
use lico_core::services::{Addon, ArchiveTools, DownloadKind, Found, InstallProblem, Package};

use super::program;

/// Start of the `.bin` files; the size of the file follows (4 bytes).
const SLICE_MAGIC: &[u8] = b"idska32\x1a";
/// The title is in the program's resources, near its start.
const TITLE_SEARCH: u64 = 2 * 1024 * 1024;

/// The file name of `path`, empty if there is none.
pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn is_program(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
}

/// What to install from `chosen`, a folder or any file of a download. `games_dir`: where games
/// are installed.
pub fn find(
    chosen: &Path,
    games_dir: &Path,
    archives: &dyn ArchiveTools,
) -> Result<Found, InstallProblem> {
    let whole = |package: &Package| check_parts(&package.installer).map(|_| ());
    if chosen.is_dir() {
        let packages = packages(chosen, games_dir)?.into_iter().map(|(_, p)| p);
        return Ok(Found {
            packages: packages.collect(),
            selected: 0,
            redirected: false,
        });
    }
    let name = file_name(chosen);
    fs::metadata(chosen).map_err(|e| InstallProblem::Unreadable(format!("{name}: {e}")))?;
    let release = ReleaseName::of_installer(&name);
    if release.is_none()
        && let Some(title) = archives.title(&name)
    {
        return Ok(archive(chosen, title, games_dir));
    }
    // Something else than an installer may be next to one: an extra, a program of the game.
    let folder = chosen.parent().unwrap_or(Path::new("/"));
    let found = match packages(folder, games_dir) {
        Err(InstallProblem::NoInstaller) => Vec::new(),
        found => found?,
    };
    let program = program::find(chosen, games_dir);
    let selected = match &release {
        // The game itself, else the one it is an add-on of.
        Some(release) => found
            .iter()
            .enumerate()
            .filter(|(_, (game, _))| game.words == release.words || release.is_addon_of(game))
            .max_by_key(|(_, (game, _))| game.words.len())
            .map(|(i, _)| i),
        // Another program is a game of its own, unless it is named like one of these.
        None if program.is_some() => {
            let stem = letters(&chosen.file_stem().unwrap_or_default().to_string_lossy());
            let is = |(game, _): &(ReleaseName, _)| letters(&game.words.join(" ")) == stem;
            found.iter().position(is)
        }
        None => (!found.is_empty()).then_some(0),
    };
    let Some(selected) = selected else {
        return match (program, &release, installer_stem(&name)) {
            (Some(found), ..) => Ok(found),
            // A `.bin` file without its program.
            (None, Some(_), Some(stem)) => Err(InstallProblem::MissingPart(format!("{stem}.exe"))),
            _ => Err(InstallProblem::UnknownFile(name)),
        };
    };
    let packages: Vec<Package> = found.into_iter().map(|(_, p)| p).collect();
    whole(&packages[selected])?;
    Ok(Found {
        redirected: packages[selected].installer != chosen,
        selected,
        packages,
    })
}

/// The game of an archive.
fn archive(file: &Path, title: String, games_dir: &Path) -> Found {
    let release = ReleaseName::of_title(&title);
    let version = release
        .as_ref()
        .map_or_else(|| "?".into(), ReleaseName::version_text);
    // The next version goes to the same folder, so it updates the game.
    let title = without_version(&title, release.and_then(|r| r.version).as_deref());
    let package = Package {
        kind: DownloadKind::Archive,
        version,
        installer: file.to_owned(),
        addons: Vec::new(),
        dir: games_dir.join(folder_name(&title)),
        files: vec![file.to_owned()],
        title,
    };
    Found {
        packages: vec![package],
        selected: 0,
        redirected: false,
    }
}

/// `Hollow Lantern v1.5` → `Hollow Lantern`.
fn without_version(title: &str, version: Option<&str>) -> String {
    let words = title.split_whitespace().take_while(|word| {
        let word = word.to_lowercase();
        Some(word.strip_prefix('v').unwrap_or(&word)) != version
    });
    let words: Vec<&str> = words.collect();
    words.join(" ").trim_end_matches([' ', '-']).to_owned()
}

/// The games whose installers are in `folder`, by title, each with its add-ons.
pub fn packages(
    folder: &Path,
    games_dir: &Path,
) -> Result<Vec<(ReleaseName, Package)>, InstallProblem> {
    let entries = fs::read_dir(folder).map_err(|e| InstallProblem::Unreadable(e.to_string()))?;
    let mut found: Vec<(ReleaseName, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_program(p) && p.is_file())
        .filter_map(|p| Some((ReleaseName::of_installer(p.file_name()?.to_str()?)?, p)))
        .collect();
    // Short names first: a game comes before its add-ons. Of the same game twice, the 64-bit
    // then the newest one is kept.
    found.sort_by(|(a, _), (b, _)| {
        (a.words.len(), &a.words)
            .cmp(&(b.words.len(), &b.words))
            .then((b.bits64, b.build).cmp(&(a.bits64, a.build)))
    });
    found.dedup_by(|next, kept| next.0.words == kept.0.words);

    let mut games: Vec<(ReleaseName, Package)> = Vec::new();
    for (name, installer) in found {
        let title = product_name(&installer).unwrap_or_else(|| name.title());
        // A file cut short is not worth saving.
        let files = match check_parts(&installer) {
            Ok(_) => parts(&installer),
            Err(_) => Vec::new(),
        };
        let game = games
            .iter_mut()
            .filter(|(game, _)| name.is_addon_of(game))
            .max_by_key(|(game, _)| game.words.len());
        if let Some((_, game)) = game {
            game.addons.push(Addon { title, installer });
            game.files.extend(files);
        } else {
            let package = Package {
                kind: DownloadKind::Installers,
                version: name.version_text(),
                dir: games_dir.join(folder_name(&title)),
                title,
                installer,
                addons: Vec::new(),
                files,
            };
            games.push((name, package));
        }
    }
    if games.is_empty() {
        return Err(InstallProblem::NoInstaller);
    }
    games.sort_by_key(|(_, g)| g.title.to_lowercase());
    Ok(games)
}

/// An installer and the `.bin` files next to it.
fn parts(installer: &Path) -> Vec<PathBuf> {
    let name = file_name(installer);
    let folder = installer.parent().unwrap_or(Path::new("/"));
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let other = e.file_name();
            other
                .to_str()
                .is_some_and(|other| installer_stem(other) == installer_stem(&name))
        })
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// The title written in the resources of a Windows program (`ProductName`).
pub(super) fn product_name(program: &Path) -> Option<String> {
    let mut head = Vec::new();
    File::open(program)
        .ok()?
        .take(TITLE_SEARCH)
        .read_to_end(&mut head)
        .ok()?;
    let key: Vec<u8> = "ProductName\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let start = head.windows(key.len()).position(|w| w == key)? + key.len();
    let text: Vec<u16> = head[start..]
        .as_chunks()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        // Zeros align the value.
        .skip_while(|c| *c == 0)
        .take_while(|c| *c != 0)
        .take(200)
        .collect();
    let title = String::from_utf16(&text).ok()?.trim().to_owned();
    (!title.is_empty() && !title.contains(char::is_control)).then_some(title)
}

/// Characters Windows refuses in names.
pub const FORBIDDEN: [char; 8] = ['<', '>', ':', '"', '\\', '|', '?', '*'];

/// A folder name both Linux and Windows accept.
pub(super) fn folder_name(title: &str) -> String {
    let kept: String = title
        .chars()
        .filter(|c| !FORBIDDEN.contains(c) && *c != '/' && !c.is_control())
        .collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    let name = words.join(" ");
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() { "game" } else { name }.to_owned()
}

/// Checks the `<installer>-1.bin`, `-2.bin`... files and returns the bytes to install, program
/// included. The number of files is not known: a missing last one is only seen by the installer.
pub fn check_parts(installer: &Path) -> Result<u64, InstallProblem> {
    let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
    let mut total =
        size(installer).ok_or_else(|| InstallProblem::MissingPart(file_name(installer)))?;
    let mut magic = [0; 2];
    let program = File::open(installer).and_then(|mut f| f.read_exact(&mut magic));
    if program.is_err() || &magic != b"MZ" {
        return Err(InstallProblem::BrokenPart(file_name(installer)));
    }
    let start = format!(
        "{}-",
        installer.file_stem().unwrap_or_default().to_string_lossy()
    );
    let folder = installer.parent().unwrap_or(Path::new("/"));
    let last = fs::read_dir(folder)
        .map_err(|e| InstallProblem::Unreadable(e.to_string()))?
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let number = file.strip_prefix(&start)?.strip_suffix(".bin")?;
            number.parse::<u32>().ok()
        })
        .max()
        .unwrap_or(0);
    for n in 1..=last {
        let part = folder.join(format!("{start}{n}.bin"));
        let bytes = size(&part).ok_or_else(|| InstallProblem::MissingPart(file_name(&part)))?;
        let mut head = [0; 12];
        let read = File::open(&part).and_then(|mut f| f.read_exact(&mut head));
        let (magic, declared) = head.split_at(SLICE_MAGIC.len());
        let declared = declared.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b));
        // Another start = another format of GOG's, whose size is not known.
        if read.is_err() || (magic == SLICE_MAGIC && declared != bytes) {
            return Err(InstallProblem::BrokenPart(file_name(&part)));
        }
        total += bytes;
    }
    Ok(total)
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
