//! Expands an absolute path pattern to the existing paths it matches: `*`, `?`, `[abc]` inside a
//! component, `**` for any depth (bounded), `\` escapes a special character. Windows paths
//! (inside Wine prefixes) can be matched without case, like Windows does.
//! Reads only the folders the pattern walks through.

use std::path::{Path, PathBuf};

/// Deepest folder level `**` descends to (save folders are shallow; keeps walks cheap).
const MAX_RECURSION: usize = 6;

/// Escapes the pattern characters of `text` (for placeholder values inserted in a pattern).
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Existing paths matching `pattern` (absolute, `/`-separated), sorted.
pub fn expand(pattern: &str, ignore_case: bool) -> Vec<PathBuf> {
    if !pattern.starts_with('/') {
        return Vec::new();
    }
    let parts: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let mut found = Vec::new();
    walk(Path::new("/"), &parts, ignore_case, 0, &mut found);
    found.sort();
    found.dedup();
    found
}

fn walk(dir: &Path, parts: &[&str], ignore_case: bool, depth: usize, found: &mut Vec<PathBuf>) {
    let Some((part, rest)) = parts.split_first() else {
        found.push(dir.to_path_buf());
        return;
    };
    if *part == "**" {
        // Zero folders, then one more level each time.
        walk(dir, rest, ignore_case, depth, found);
        if depth < MAX_RECURSION {
            for child in children(dir).into_iter().filter(|c| c.is_dir()) {
                walk(&child, parts, ignore_case, depth + 1, found);
            }
        }
        return;
    }
    let tokens = tokenize(part);
    if let Some(literal) = literal(&tokens) {
        let exact = dir.join(&literal);
        if exact.exists() {
            walk(&exact, rest, ignore_case, depth, found);
            return;
        }
        if !ignore_case {
            return;
        }
    }
    for child in children(dir) {
        let Some(name) = child.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if matches(&tokens, name, ignore_case) && (rest.is_empty() || child.is_dir()) {
            walk(&child, rest, ignore_case, depth, found);
        }
    }
}

fn children(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// One element of a component pattern.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Char(char),
    AnyChar,
    AnyRun,
    /// `[...]`: one of these characters (`!`/`^` first = none of them).
    Class(Vec<char>, bool),
}

fn tokenize(part: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = part.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => tokens.push(Token::Char(chars.next().unwrap_or('\\'))),
            '*' => tokens.push(Token::AnyRun),
            '?' => tokens.push(Token::AnyChar),
            '[' => {
                let mut set = Vec::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == ']' {
                        closed = true;
                        break;
                    }
                    set.push(c);
                }
                if closed {
                    let negated = matches!(set.first(), Some('!' | '^'));
                    if negated {
                        set.remove(0);
                    }
                    tokens.push(Token::Class(set, negated));
                } else {
                    tokens.push(Token::Char('['));
                    tokens.extend(set.into_iter().map(Token::Char));
                }
            }
            c => tokens.push(Token::Char(c)),
        }
    }
    tokens
}

/// The component text when it has no wildcard.
fn literal(tokens: &[Token]) -> Option<String> {
    tokens
        .iter()
        .map(|t| match t {
            Token::Char(c) => Some(*c),
            _ => None,
        })
        .collect()
}

fn same(a: char, b: char, ignore_case: bool) -> bool {
    a == b || (ignore_case && a.to_lowercase().eq(b.to_lowercase()))
}

fn matches(tokens: &[Token], name: &str, ignore_case: bool) -> bool {
    let name: Vec<char> = name.chars().collect();
    matches_at(tokens, &name, ignore_case)
}

fn matches_at(tokens: &[Token], name: &[char], ignore_case: bool) -> bool {
    let Some((token, rest)) = tokens.split_first() else {
        return name.is_empty();
    };
    match token {
        Token::AnyRun => (0..=name.len()).any(|i| matches_at(rest, &name[i..], ignore_case)),
        _ => {
            let Some((c, tail)) = name.split_first() else {
                return false;
            };
            let ok = match token {
                Token::Char(t) => same(*t, *c, ignore_case),
                Token::AnyChar => true,
                Token::Class(set, negated) => {
                    set.iter().any(|s| same(*s, *c, ignore_case)) != *negated
                }
                Token::AnyRun => false,
            };
            ok && matches_at(rest, tail, ignore_case)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("Saves/slot1")).unwrap();
        fs::write(root.join("Saves/a.celeste"), "").unwrap();
        fs::write(root.join("Saves/b.celeste"), "").unwrap();
        fs::write(root.join("Saves/settings.txt"), "").unwrap();
        fs::write(root.join("Saves/slot1/deep.sav"), "").unwrap();
        fs::write(root.join("profile1.ojs"), "").unwrap();
        fs::write(root.join("profile2.ojs"), "").unwrap();
        fs::write(root.join("save[x].txt"), "").unwrap();
        dir
    }

    fn names(base: &Path, found: Vec<PathBuf>) -> Vec<String> {
        found
            .iter()
            .map(|p| p.strip_prefix(base).unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn wildcards_classes_and_recursion() {
        let dir = tree();
        let base = escape(&dir.path().to_string_lossy());
        let run = |pattern: &str, ignore_case| {
            names(
                dir.path(),
                expand(&format!("{base}/{pattern}"), ignore_case),
            )
        };
        assert_eq!(
            run("Saves/*.celeste", false),
            ["Saves/a.celeste", "Saves/b.celeste"]
        );
        assert_eq!(run("profile[13].ojs", false), ["profile1.ojs"]);
        assert_eq!(run("profile[!1].ojs", false), ["profile2.ojs"]);
        assert_eq!(run("profile?.ojs", false).len(), 2);
        assert_eq!(run("**/*.sav", false), ["Saves/slot1/deep.sav"]);
        assert_eq!(run("Saves", false), ["Saves"]);
        assert_eq!(run(r"save\[x\].txt", false), ["save[x].txt"]);
        assert!(run("Missing/*", false).is_empty());
    }

    #[test]
    fn windows_paths_ignore_case() {
        let dir = tree();
        let base = escape(&dir.path().to_string_lossy());
        let pattern = format!("{base}/saves/SLOT1/Deep.SAV");
        assert!(expand(&pattern, false).is_empty());
        assert_eq!(
            names(dir.path(), expand(&pattern, true)),
            ["Saves/slot1/deep.sav"]
        );
    }

    #[test]
    fn relative_patterns_match_nothing() {
        assert!(expand("relative/*", false).is_empty());
        assert_eq!(escape("a[b]*"), r"a\[b\]\*");
    }
}
