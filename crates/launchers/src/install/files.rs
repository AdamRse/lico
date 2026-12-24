//! What a folder of gog.com downloads holds: installers (`setup_<name>_<version>_(<build>).exe`)
//! grouped into games and their add-ons by name (`find`), and the check that every file of an
//! installer is there and whole (`check_parts`). Read-only; must not run anything.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use lico_core::services::{Addon, InstallProblem, Package};

/// Start of the `.bin` files; the size of the file follows (4 bytes).
const SLICE_MAGIC: &[u8] = b"idska32\x1a";
/// The title is in the program's resources, near its start.
const TITLE_SEARCH: u64 = 2 * 1024 * 1024;

/// What the name of an installer says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Name {
    words: Vec<String>,
    /// GOG's build number, 0 if absent.
    build: u64,
    bits64: bool,
}

impl Name {
    /// Reads `setup_<words>_<version>_(<notes>)...`; `None` if it is not an installer's name.
    fn parse(stem: &str) -> Option<Self> {
        let stem = stem.to_lowercase();
        let mut name = Self {
            words: Vec::new(),
            build: 0,
            bits64: false,
        };
        let mut version = false;
        for token in stem.strip_prefix("setup_")?.split(['_', ' ']) {
            if let Some(note) = token.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
                name.bits64 |= note == "64bit";
                name.build = note.parse().unwrap_or(name.build);
                version = true;
            } else if !name.words.is_empty() && is_version(token) {
                version = true;
            } else if !version && !matches!(token, "" | "-") {
                name.words.push(token.to_owned());
            }
        }
        (!name.words.is_empty()).then_some(name)
    }

    /// Whether this is an add-on of `game`: `reanimal red flags` of `reanimal`, but not
    /// `game 2` of `game`.
    fn is_addon_of(&self, game: &Self) -> bool {
        self.words
            .strip_prefix(game.words.as_slice())
            .and_then(<[String]>::first)
            .is_some_and(|next| !is_number(next))
    }

    /// `foxhead masks` → `Foxhead Masks`.
    fn title(&self) -> String {
        let capital = |word: &String| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        };
        self.words.iter().map(capital).collect::<Vec<_>>().join(" ")
    }
}

/// `2.0.1b`, `v1.4`, `gog-3`.
fn is_version(token: &str) -> bool {
    let digits = |t: &str| t.starts_with(|c: char| c.is_ascii_digit());
    let number = token.strip_prefix('v').unwrap_or(token);
    (digits(number) && (number.contains('.') || number != token))
        || token.strip_prefix("gog-").is_some_and(digits)
}

/// Number of a sequel: `2`, `iii`.
fn is_number(word: &str) -> bool {
    word.bytes().all(|b| b.is_ascii_digit()) || word.bytes().all(|b| b"ivx".contains(&b))
}

/// The games of `folder`, by title, each with its add-ons; `games_dir`: where games are installed.
pub fn find(folder: &Path, games_dir: &Path) -> Result<Vec<Package>, InstallProblem> {
    let entries = fs::read_dir(folder).map_err(|e| InstallProblem::Unreadable(e.to_string()))?;
    let mut found: Vec<(Name, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && p.is_file())
        .filter_map(|p| Some((Name::parse(p.file_stem()?.to_str()?)?, p)))
        .collect();
    // Short names first: a game comes before its add-ons. Of the same game twice, the 64-bit
    // then the newest one is kept.
    found.sort_by(|(a, _), (b, _)| {
        (a.words.len(), &a.words)
            .cmp(&(b.words.len(), &b.words))
            .then((b.bits64, b.build).cmp(&(a.bits64, a.build)))
    });
    found.dedup_by(|next, kept| next.0.words == kept.0.words);

    let mut games: Vec<(Name, Package)> = Vec::new();
    for (name, installer) in found {
        let title = product_name(&installer).unwrap_or_else(|| name.title());
        let game = games
            .iter_mut()
            .filter(|(game, _)| name.is_addon_of(game))
            .max_by_key(|(game, _)| game.words.len());
        if let Some((_, game)) = game {
            game.addons.push(Addon { title, installer });
        } else {
            let package = Package {
                dir: games_dir.join(folder_name(&title)),
                title,
                installer,
                addons: Vec::new(),
            };
            games.push((name, package));
        }
    }
    if games.is_empty() {
        return Err(InstallProblem::NoInstaller);
    }
    let mut games: Vec<Package> = games.into_iter().map(|(_, g)| g).collect();
    games.sort_by_key(|g| g.title.to_lowercase());
    Ok(games)
}

/// The title written in the resources of a Windows program (`ProductName`).
fn product_name(program: &Path) -> Option<String> {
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
fn folder_name(title: &str) -> String {
    let kept: String = title
        .chars()
        .filter(|c| !FORBIDDEN.contains(c) && *c != '/' && !c.is_control())
        .collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    let name = words.join(" ");
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() { "GOG" } else { name }.to_owned()
}

/// Checks the `<installer>-1.bin`, `-2.bin`... files and returns the bytes to install, program
/// included. The number of files is not known: a missing last one is only seen by the installer.
pub fn check_parts(installer: &Path) -> Result<u64, InstallProblem> {
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
    let mut total = size(installer).ok_or_else(|| InstallProblem::MissingPart(name(installer)))?;
    let mut magic = [0; 2];
    let program = File::open(installer).and_then(|mut f| f.read_exact(&mut magic));
    if program.is_err() || &magic != b"MZ" {
        return Err(InstallProblem::BrokenPart(name(installer)));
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
        let bytes = size(&part).ok_or_else(|| InstallProblem::MissingPart(name(&part)))?;
        let mut head = [0; 12];
        let read = File::open(&part).and_then(|mut f| f.read_exact(&mut head));
        let (magic, declared) = head.split_at(SLICE_MAGIC.len());
        let declared = declared.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b));
        // Another start = another format of GOG's, whose size is not known.
        if read.is_err() || (magic == SLICE_MAGIC && declared != bytes) {
            return Err(InstallProblem::BrokenPart(name(&part)));
        }
        total += bytes;
    }
    Ok(total)
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
