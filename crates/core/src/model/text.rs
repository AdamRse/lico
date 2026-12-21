//! Text helpers shared by the model and the UIs: `slug` turns a display name into a readable,
//! stable id (`Été 2` → `ete-2`) for store-less games and emulator profiles; `expand_home`
//! resolves `~/` in paths typed by the user.

use std::path::{Path, PathBuf};

/// Replaces a leading `~` (alone or `~/...`) with `home`; other paths are kept as written.
pub fn expand_home(path: &str, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(path),
    }
}

/// Lowercase ASCII words joined by `-`, accents folded; empty if nothing is left.
pub fn slug(text: &str) -> String {
    let mut slug = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if let Some(plain) = fold_accent(c) {
            slug.push_str(plain);
        } else if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

/// `base`, or `base-2`, `base-3`... : the first one `free` accepts.
pub fn unique_id(base: &str, free: impl Fn(&str) -> bool) -> String {
    if free(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| free(id))
        .unwrap_or_else(|| base.to_owned())
}

/// ASCII form of common accented Latin letters (French first).
fn fold_accent(c: char) -> Option<&'static str> {
    const TABLE: [(&str, &str); 10] = [
        ("àâäáãå", "a"),
        ("éèêë", "e"),
        ("îïíì", "i"),
        ("ôöóòõ", "o"),
        ("ûüúù", "u"),
        ("ç", "c"),
        ("ñ", "n"),
        ("ÿ", "y"),
        ("œ", "oe"),
        ("æ", "ae"),
    ];
    TABLE
        .iter()
        .find(|(chars, _)| chars.contains(c))
        .map(|(_, plain)| *plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Été 2: Le Retour!"), "ete-2-le-retour");
        assert_eq!(slug("Super Nintendo"), "super-nintendo");
        assert_eq!(slug("???"), "");
    }

    #[test]
    fn unique_ids() {
        let taken = ["a", "a-2"];
        assert_eq!(unique_id("a", |id| !taken.contains(&id)), "a-3");
        assert_eq!(unique_id("b", |id| !taken.contains(&id)), "b");
    }
}
