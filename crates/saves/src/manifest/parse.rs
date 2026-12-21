//! Streaming reader of the Ludusavi manifest YAML: one top-level entry at a time is built as a
//! small `Node` tree, turned into a `ManifestEntry`, then dropped, so memory stays low on the
//! 17 MB file. Only what lico needs is kept: save/config file rules, Steam and GOG ids, aliases.

use std::borrow::Cow;

use lico_core::model::{RuleOs, RuleWhen, SaveRule};
use saphyr_parser::{Event, Parser};

/// One game of the manifest, as lico uses it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ManifestEntry {
    pub name: String,
    pub steam_ids: Vec<u64>,
    pub gog_ids: Vec<u64>,
    /// This entry only points to another entry (`alias: <name>`).
    pub alias: Option<String>,
    pub rules: Vec<SaveRule>,
}

/// The manifest could not be read.
#[derive(Debug, thiserror::Error)]
#[error("invalid manifest: {0}")]
pub struct ParseError(String);

/// A YAML value of one entry.
#[derive(Debug)]
enum Node {
    Scalar(String),
    Seq(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Self::Map(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Scalar(s) => Some(s),
            _ => None,
        }
    }

    fn items(&self) -> &[Node] {
        match self {
            Self::Seq(items) => items,
            _ => &[],
        }
    }

    fn entries(&self) -> &[(String, Node)] {
        match self {
            Self::Map(items) => items,
            _ => &[],
        }
    }
}

type Events<'a> = Parser<'a, saphyr_parser::StrInput<'a>>;

fn next<'a>(events: &mut Events<'a>) -> Result<Event<'a>, ParseError> {
    match events.next() {
        Some(Ok((event, _))) => Ok(event),
        Some(Err(err)) => Err(ParseError(err.to_string())),
        None => Err(ParseError("unexpected end".into())),
    }
}

fn scalar(value: Cow<'_, str>) -> String {
    value.into_owned()
}

/// Reads the value starting with `first`.
fn node<'a>(events: &mut Events<'a>, first: Event<'a>) -> Result<Node, ParseError> {
    match first {
        Event::Scalar(value, ..) => Ok(Node::Scalar(scalar(value))),
        Event::SequenceStart(..) => {
            let mut items = Vec::new();
            loop {
                match next(events)? {
                    Event::SequenceEnd => return Ok(Node::Seq(items)),
                    other => items.push(node(events, other)?),
                }
            }
        }
        Event::MappingStart(..) => {
            let mut items = Vec::new();
            loop {
                match next(events)? {
                    Event::MappingEnd => return Ok(Node::Map(items)),
                    Event::Scalar(key, ..) => {
                        let value = next(events)?;
                        items.push((scalar(key), node(events, value)?));
                    }
                    other => return Err(ParseError(format!("unsupported key {other:?}"))),
                }
            }
        }
        // Anchors/aliases are not used by the manifest: read as empty.
        _ => Ok(Node::Scalar(String::new())),
    }
}

/// Reads every entry of `text`, calling `found` for those with file rules or an alias.
pub fn parse(text: &str, mut found: impl FnMut(ManifestEntry)) -> Result<(), ParseError> {
    let mut events = Parser::new_from_str(text);
    // Skip to the top-level mapping.
    loop {
        match next(&mut events)? {
            Event::MappingStart(..) => break,
            Event::StreamEnd => return Ok(()),
            _ => {}
        }
    }
    loop {
        match next(&mut events)? {
            Event::MappingEnd => return Ok(()),
            Event::Scalar(name, ..) => {
                let first = next(&mut events)?;
                let value = node(&mut events, first)?;
                let entry = entry(scalar(name), &value);
                if !entry.rules.is_empty() || entry.alias.is_some() {
                    found(entry);
                }
            }
            other => return Err(ParseError(format!("unexpected {other:?}"))),
        }
    }
}

fn entry(name: String, value: &Node) -> ManifestEntry {
    let id = |node: Option<&Node>| {
        node.and_then(Node::text)
            .and_then(|t| t.parse::<u64>().ok())
    };
    let mut steam_ids: Vec<u64> = id(value.get("steam").and_then(|s| s.get("id")))
        .into_iter()
        .collect();
    let mut gog_ids: Vec<u64> = id(value.get("gog").and_then(|s| s.get("id")))
        .into_iter()
        .collect();
    if let Some(ids) = value.get("id") {
        let extra = |key| {
            ids.get(key)
                .map(Node::items)
                .unwrap_or_default()
                .iter()
                .filter_map(|n| n.text()?.parse::<u64>().ok())
                .collect::<Vec<_>>()
        };
        steam_ids.extend(extra("steamExtra"));
        gog_ids.extend(extra("gogExtra"));
    }
    let rules = value
        .get("files")
        .map(Node::entries)
        .unwrap_or_default()
        .iter()
        .map(|(path, info)| rule(path, info))
        .collect();
    ManifestEntry {
        name,
        steam_ids,
        gog_ids,
        alias: value.get("alias").and_then(Node::text).map(str::to_owned),
        rules,
    }
}

fn rule(path: &str, info: &Node) -> SaveRule {
    let texts = |node: Option<&Node>| -> Vec<String> {
        node.map(Node::items)
            .unwrap_or_default()
            .iter()
            .filter_map(|n| n.text().map(str::to_owned))
            .collect()
    };
    let when = info
        .get("when")
        .map(Node::items)
        .unwrap_or_default()
        .iter()
        .map(|w| RuleWhen {
            os: w
                .get("os")
                .and_then(Node::text)
                .filter(|s| !s.is_empty())
                .map(RuleOs::parse),
            store: w
                .get("store")
                .and_then(Node::text)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        })
        .collect();
    SaveRule {
        path: path.to_owned(),
        tags: texts(info.get("tags")),
        when,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"---
"!Anyway!":
  cloud:
    steam: true
  files:
    "<winLocalAppData>/anyway":
      tags:
        - save
      when:
        - os: windows
  id:
    steamExtra:
      - 867990
  installDir:
    Anyway: {}
  steam:
    id: 866510
"!BurnToDie!":
  steam:
    id: 928700
Celeste:
  files:
    "<base>/Saves/*.celeste":
      tags:
        - save
      when:
        - os: windows
          store: steam
    <home>/.local/share/Celeste/Saves: {}
  gog:
    id: 1234
  registry:
    HKEY_CURRENT_USER/Software/X:
      tags:
        - save
Celeste Classic:
  alias: Celeste
"#;

    #[test]
    fn reads_rules_ids_and_aliases() {
        let mut all = Vec::new();
        parse(SAMPLE, |e| all.push(e)).unwrap();
        let names: Vec<&str> = all.iter().map(|e| e.name.as_str()).collect();
        // Entries without files nor alias are skipped.
        assert_eq!(names, ["!Anyway!", "Celeste", "Celeste Classic"]);
        assert_eq!(all[0].steam_ids, [866510, 867990]);
        assert_eq!(
            all[0].rules[0].to_line(),
            "<winLocalAppData>/anyway\tsave\twindows/"
        );
        assert_eq!(all[1].gog_ids, [1234]);
        assert_eq!(
            all[1].rules[0].to_line(),
            "<base>/Saves/*.celeste\tsave\twindows/steam"
        );
        assert_eq!(all[1].rules[1].path, "<home>/.local/share/Celeste/Saves");
        assert!(all[1].rules[1].when.is_empty());
        assert_eq!(all[2].alias.as_deref(), Some("Celeste"));
    }

    #[test]
    fn broken_yaml_is_an_error() {
        assert!(parse("a: [b", |_| {}).is_err());
        assert!(parse("", |_| {}).is_ok());
    }
}
