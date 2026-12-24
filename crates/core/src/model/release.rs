//! `ReleaseName`: what the file name of a downloaded game says (words of the title, version,
//! build), for GOG's installers (`setup_<name>_<version>_(<build>).exe`, `-1.bin`...) and for
//! archives; which of two releases is newer, when their names tell. Pure, no I/O.

use std::cmp::Ordering;

/// What a file name says of the game in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseName {
    /// Words of the title, in lower case.
    pub words: Vec<String>,
    /// As written, `v` left out.
    pub version: Option<String>,
    /// GOG's build number, 0 if absent.
    pub build: u64,
    pub bits64: bool,
}

/// Name of an installer without `.exe`, or `-2.bin` for the files that go with it.
pub fn installer_stem(file: &str) -> Option<&str> {
    let (stem, extension) = file.rsplit_once('.')?;
    if extension.eq_ignore_ascii_case("exe") {
        return Some(stem);
    }
    let (stem, number) = stem.rsplit_once('-')?;
    let numbered = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    (extension.eq_ignore_ascii_case("bin") && numbered).then_some(stem)
}

impl ReleaseName {
    /// Reads the name of an installer's file; `None` if it is not one of GOG's.
    pub fn of_installer(file: &str) -> Option<Self> {
        let stem = installer_stem(file)?.to_lowercase();
        Self::read(stem.strip_prefix("setup_")?.split(['_', ' ']))
    }

    /// Reads the title of an archive (`Hollow Lantern v1.5`).
    pub fn of_title(title: &str) -> Option<Self> {
        Self::read(title.to_lowercase().split_whitespace())
    }

    fn read<'a>(tokens: impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut name = Self {
            words: Vec::new(),
            version: None,
            build: 0,
            bits64: false,
        };
        let mut title = true;
        for token in tokens {
            if let Some(note) = token.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
                name.bits64 |= note == "64bit";
                name.build = note.parse().unwrap_or(name.build);
                title = false;
            } else if !name.words.is_empty() && is_version(token) {
                let version = token.strip_prefix('v').unwrap_or(token);
                name.version.get_or_insert_with(|| version.to_owned());
                title = false;
            } else if title && !matches!(token, "" | "-") {
                name.words.push(token.to_owned());
            }
        }
        (!name.words.is_empty()).then_some(name)
    }

    /// Whether this is an add-on of `game`: `reanimal red flags` of `reanimal`, but not
    /// `game 2` of `game`.
    pub fn is_addon_of(&self, game: &Self) -> bool {
        self.words
            .strip_prefix(game.words.as_slice())
            .and_then(<[String]>::first)
            .is_some_and(|next| !is_number(next))
    }

    /// `foxhead masks` → `Foxhead Masks`.
    pub fn title(&self) -> String {
        let capital = |word: &String| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        };
        self.words.iter().map(capital).collect::<Vec<_>>().join(" ")
    }

    /// Version and build, to be shown: `2.0.1b (96037)`.
    pub fn version_text(&self) -> String {
        match (&self.version, self.build) {
            (Some(version), 0) => version.clone(),
            (Some(version), build) => format!("{version} ({build})"),
            (None, 0) => "?".into(),
            (None, build) => format!("({build})"),
        }
    }

    /// How old this release is next to `other`, of the same game: the version decides, then
    /// the build. `None` when the names do not tell, or contradict themselves.
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        let builds = (self.build > 0 && other.build > 0).then(|| self.build.cmp(&other.build));
        let version = match (&self.version, &other.version) {
            (Some(a), Some(b)) => compare_versions(a, b)?,
            _ => return None,
        };
        match (version, builds) {
            (Ordering::Equal, Some(build)) => Some(build),
            (Ordering::Equal, None) => (self.build == other.build).then_some(Ordering::Equal),
            (version, Some(build)) if build == version.reverse() => None,
            (version, _) => Some(version),
        }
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

/// `2.0.1b` → `2`, `0`, `1`, `b`.
fn parts(version: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    for piece in version.split(['.', '-', '+']) {
        let mut rest = piece;
        while let Some(first) = rest.chars().next() {
            let digit = first.is_ascii_digit();
            let end = rest
                .find(|c: char| c.is_ascii_digit() != digit)
                .unwrap_or(rest.len());
            let (part, after) = rest.split_at(end);
            parts.push(part);
            rest = after;
        }
    }
    parts
}

/// Compares two versions; `None` when a word (`beta`, `hotfix`) makes the order a guess.
fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let order = match (a.get(i), b.get(i)) {
            (Some(a), Some(b)) if a == b => Ordering::Equal,
            (Some(a), Some(b)) => match (a.parse::<u64>(), b.parse::<u64>()) {
                (Ok(a), Ok(b)) => a.cmp(&b),
                _ if is_letter(a) && is_letter(b) => a.cmp(b),
                _ => return None,
            },
            (Some(more), None) => longer(more)?,
            (None, Some(more)) => longer(more)?.reverse(),
            (None, None) => Ordering::Equal,
        };
        if order != Ordering::Equal {
            return Some(order);
        }
    }
    Some(Ordering::Equal)
}

fn is_letter(part: &str) -> bool {
    part.len() == 1 && part.bytes().all(|b| b.is_ascii_alphabetic())
}

/// A version with one more part: `1.0.0` is `1.0`, `1.0.1` and `1.0b` come after it.
fn longer(part: &str) -> Option<Ordering> {
    match part.parse::<u64>() {
        Ok(0) => Some(Ordering::Equal),
        Ok(_) => Some(Ordering::Greater),
        Err(_) => is_letter(part).then_some(Ordering::Greater),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(stem: &str) -> ReleaseName {
        ReleaseName::of_installer(&format!("{stem}.exe")).unwrap()
    }

    #[test]
    fn reads_installer_names() {
        let reanimal = name("setup_reanimal_2.0.1b_(96037)");
        assert_eq!(reanimal.words, ["reanimal"]);
        assert_eq!(reanimal.version_text(), "2.0.1b (96037)");
        assert_eq!(name("setup_fez_2.1.0.8").words, ["fez"]);
        assert_eq!(name("setup_portal_2_v1.4_(5)").words, ["portal", "2"]);
        assert_eq!(name("setup_1954_alcatraz_1.0").words, ["1954", "alcatraz"]);
        let ufo = name("setup_ufo_1.04_hotfix_2_(64bit)_(77)");
        assert_eq!(
            (ufo.words, ufo.build, ufo.bits64),
            (vec!["ufo".into()], 77, true)
        );
        assert_eq!(name("setup_arx_1.21_gog-3_(9)").words, ["arx"]);
        assert_eq!(ReleaseName::of_installer("patch_reanimal_1.0.exe"), None);
        assert_eq!(ReleaseName::of_installer("setup_.exe"), None);
    }

    #[test]
    fn finds_the_installer_of_a_bin_file() {
        let bin = ReleaseName::of_installer("setup_reanimal_2.0.1b_(96037)-12.bin");
        assert_eq!(bin, Some(name("setup_reanimal_2.0.1b_(96037)")));
        assert_eq!(installer_stem("a-1.bin"), Some("a"));
        for other in ["a.bin", "a-b.bin", "a-1.txt", "noext"] {
            assert_eq!(installer_stem(other), None, "{other}");
        }
    }

    #[test]
    fn reads_archive_titles() {
        let hollow = ReleaseName::of_title("Hollow Lantern v1.5").unwrap();
        assert_eq!(hollow.words, ["hollow", "lantern"]);
        assert_eq!(hollow.version.as_deref(), Some("1.5"));
        assert_eq!(ReleaseName::of_title("Portal 2").unwrap().words.len(), 2);
    }

    #[test]
    fn versions_are_ordered_only_when_they_tell() {
        use Ordering::{Equal, Greater, Less};
        for (a, b, order) in [
            ("2.0.1b", "2.0.1", Some(Greater)),
            ("2.0.1b", "2.0.1c", Some(Less)),
            ("1.10", "1.9", Some(Greater)),
            ("1.0", "1.0.0", Some(Equal)),
            ("1.0", "1.0.beta", None),
            ("1.0rc", "1.0hotfix", None),
        ] {
            assert_eq!(compare_versions(a, b), order, "{a} {b}");
            assert_eq!(compare_versions(b, a), order.map(Ordering::reverse));
        }
    }

    #[test]
    fn the_build_settles_equal_versions() {
        let cmp = |a: &str, b: &str| name(a).compare(&name(b));
        assert_eq!(
            cmp("setup_a_1.0_(8)", "setup_a_1.0_(9)"),
            Some(Ordering::Less)
        );
        assert_eq!(
            cmp("setup_a_1.1_(9)", "setup_a_1.0_(8)"),
            Some(Ordering::Greater)
        );
        assert_eq!(
            cmp("setup_a_1.1_(8)", "setup_a_1.0_(9)"),
            None,
            "contradiction"
        );
        assert_eq!(cmp("setup_a_(8)", "setup_a_(9)"), None, "no version");
        assert_eq!(cmp("setup_a_1.0", "setup_a_1.0_(9)"), None);
    }
}
