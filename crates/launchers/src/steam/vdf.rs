//! Reader for Valve's text KeyValues format (`libraryfolders.vdf`, `appmanifest_*.acf`):
//! `"key" "value"` pairs and `"key" { ... }` blocks, `//` comments, `[$OS]` conditions ignored.
//! Keys are looked up case-insensitively (Steam writes `StateFlags` or `stateflags`).
//! Must not touch files: it parses text given by the caller.

use std::fmt;

/// A parsed value: a string or a block of key/value pairs (order kept, duplicates allowed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vdf {
    Str(String),
    Block(Vec<(String, Vdf)>),
}

/// A syntax error with the byte offset where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdfError {
    pub offset: usize,
    pub message: &'static str,
}

impl fmt::Display for VdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at byte {})", self.message, self.offset)
    }
}

impl std::error::Error for VdfError {}

impl Vdf {
    /// The first value under `key` (case-insensitive), if this is a block.
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Block(items) => items
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    /// The string under `key`, if any.
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Str(s) => Some(s),
            Vdf::Block(_) => None,
        }
    }

    /// Pairs of this block (empty for a string).
    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Block(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

/// Parses a whole document: its top-level pairs as one block.
pub fn parse(text: &str) -> Result<Vdf, VdfError> {
    let mut lexer = Lexer { text, pos: 0 };
    let items = parse_block(&mut lexer, false)?;
    Ok(Vdf::Block(items))
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Str(String),
    Open,
    Close,
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn error(&self, message: &'static str) -> VdfError {
        VdfError {
            offset: self.pos,
            message,
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    /// Skips spaces, comments and `[$CONDITION]` tags.
    fn skip_trivia(&mut self) {
        loop {
            let rest = self.rest();
            let trimmed = rest.trim_start();
            self.pos += rest.len() - trimmed.len();
            if trimmed.starts_with("//") {
                self.pos += trimmed.find('\n').unwrap_or(trimmed.len());
            } else if trimmed.starts_with('[') {
                self.pos += trimmed.find(']').map_or(trimmed.len(), |i| i + 1);
            } else {
                return;
            }
        }
    }

    fn next(&mut self) -> Result<Option<Token>, VdfError> {
        self.skip_trivia();
        let mut chars = self.rest().chars();
        let Some(first) = chars.next() else {
            return Ok(None);
        };
        match first {
            '{' => {
                self.pos += 1;
                Ok(Some(Token::Open))
            }
            '}' => {
                self.pos += 1;
                Ok(Some(Token::Close))
            }
            '"' => self.quoted().map(|s| Some(Token::Str(s))),
            _ => {
                let rest = self.rest();
                let end = rest
                    .find(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '"'))
                    .unwrap_or(rest.len());
                let word = rest[..end].to_owned();
                self.pos += end;
                Ok(Some(Token::Str(word)))
            }
        }
    }

    /// A `"quoted"` string; `\\`, `\"`, `\n`, `\t` are unescaped.
    fn quoted(&mut self) -> Result<String, VdfError> {
        let start = self.pos;
        let mut out = String::new();
        let mut chars = self.rest().char_indices().skip(1);
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    self.pos += i + 1;
                    return Ok(out);
                }
                '\\' => match chars.next().map(|(_, e)| e) {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => break,
                },
                _ => out.push(c),
            }
        }
        self.pos = start;
        Err(self.error("unclosed quoted string"))
    }
}

/// Pairs until `}` (when `nested`) or the end of the text.
fn parse_block(lexer: &mut Lexer<'_>, nested: bool) -> Result<Vec<(String, Vdf)>, VdfError> {
    let mut items = Vec::new();
    loop {
        let key = match lexer.next()? {
            Some(Token::Str(key)) => key,
            Some(Token::Close) if nested => return Ok(items),
            None if !nested => return Ok(items),
            None => return Err(lexer.error("missing `}`")),
            Some(_) => return Err(lexer.error("expected a key")),
        };
        let value = match lexer.next()? {
            Some(Token::Str(value)) => Vdf::Str(value),
            Some(Token::Open) => Vdf::Block(parse_block(lexer, true)?),
            _ => return Err(lexer.error("expected a value after the key")),
        };
        items.push((key, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_blocks_and_escapes() {
        let doc = parse(
            r#"
            // comment
            "AppState"
            {
                "appid"     "620"
                "name"      "Portal \"2\""
                "path"      "C:\\Games"
                unquoted    value
                "UserConfig" { "language" "french" } [$WIN32]
            }
            "#,
        )
        .unwrap();
        let app = doc.get("appstate").unwrap();
        assert_eq!(app.str("AppID"), Some("620"));
        assert_eq!(app.str("name"), Some("Portal \"2\""));
        assert_eq!(app.str("path"), Some("C:\\Games"));
        assert_eq!(app.str("unquoted"), Some("value"));
        assert_eq!(
            app.get("userconfig").unwrap().str("language"),
            Some("french")
        );
        assert_eq!(app.str("userconfig"), None);
        assert_eq!(app.entries().len(), 5);
    }

    #[test]
    fn reports_broken_documents() {
        assert!(parse(r#""a" { "b" "c" "#).is_err());
        assert!(parse(r#""a" "unclosed"#).is_err());
        assert!(parse(r#""a""#).is_err());
        assert!(parse("}").is_err());
        assert_eq!(parse("").unwrap(), Vdf::Block(vec![]));
    }
}
