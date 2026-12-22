//! Changes a few settings of `config.toml` in place, keeping the user's comments and layout
//! (toml_edit). Used by the desktop UI's settings. The result is checked with the normal
//! parser before writing: a change that would break its section is refused.
//! Must not hold UI logic; callers pass plain values.

use std::path::Path;

use toml_edit::{Array, DocumentMut, Item, Table, Value};

use super::{DEFAULT_CONFIG_TOML, parse};
use crate::error::{StorageError, StorageResult};
use crate::fsutil;

/// A setting value to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditValue {
    Int(i64),
    Bool(bool),
    Str(String),
    StrList(Vec<String>),
    /// Removes the key (optional settings back to their default).
    Unset,
}

impl EditValue {
    fn to_toml(&self) -> Value {
        match self {
            Self::Int(i) => Value::from(*i),
            Self::Bool(b) => Value::from(*b),
            Self::Str(s) => Value::from(s.as_str()),
            Self::StrList(items) => {
                Value::Array(items.iter().map(String::as_str).collect::<Array>())
            }
            // Never written: `edit_text` removes the key instead.
            Self::Unset => Value::from(""),
        }
    }
}

/// Sets `key = value` pairs in table `section` (e.g. `input` or `input.keyboard`) of the config
/// file, creating the file from the commented default if missing.
pub fn set_values(path: &Path, section: &str, values: &[(&str, EditValue)]) -> StorageResult<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_CONFIG_TOML.to_owned(),
        Err(e) => return Err(StorageError::io("cannot read", path, e)),
    };
    let edited = edit_text(&text, section, values)?;
    let issues = parse(&edited, path).issues;
    let top = section.split('.').next().unwrap_or(section);
    if let Some(issue) = issues
        .iter()
        .find(|i| i.section.as_deref() == Some(top) || i.section.is_none())
    {
        return Err(StorageError::InvalidEdit(issue.message.clone()));
    }
    fsutil::write_atomic(path, edited.as_bytes())
}

/// Applies the changes to config text (pure, for tests).
pub fn edit_text(text: &str, section: &str, values: &[(&str, EditValue)]) -> StorageResult<String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| StorageError::InvalidEdit(e.message().to_owned()))?;
    let mut table: &mut Table = doc.as_table_mut();
    for part in section.split('.') {
        let item = table
            .entry(part)
            .or_insert_with(|| Item::Table(Table::new()));
        table = item
            .as_table_mut()
            .ok_or_else(|| StorageError::InvalidEdit(format!("`{part}` is not a table")))?;
    }
    for (key, value) in values {
        if *value == EditValue::Unset {
            table.remove(key);
            continue;
        }
        match table.get_mut(key).and_then(Item::as_value_mut) {
            // Keep the comment/spacing around the old value.
            Some(old) => {
                let decor = old.decor().clone();
                *old = value.to_toml();
                *old.decor_mut() = decor;
            }
            None => {
                table.insert(key, Item::Value(value.to_toml()));
            }
        }
    }
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_comments_and_changes_values() {
        let text =
            "# top\n[input]\n# hold\nemergency_exit_hold_ms = 3000 # ms\nguide = [\"Mode\"]\n";
        let out = edit_text(
            text,
            "input",
            &[
                ("emergency_exit_hold_ms", EditValue::Int(5000)),
                (
                    "emergency_exit_gamepad",
                    EditValue::StrList(vec!["Select".into(), "Start".into()]),
                ),
            ],
        )
        .unwrap();
        assert!(out.contains("# top\n[input]\n# hold\nemergency_exit_hold_ms = 5000 # ms\n"));
        assert!(out.contains("emergency_exit_gamepad = [\"Select\", \"Start\"]"));
    }

    #[test]
    fn unset_removes_a_key() {
        let out = edit_text(
            "[nas]\nport = 22\nhost = \"x\"\n",
            "nas",
            &[("port", EditValue::Unset), ("user", EditValue::Unset)],
        )
        .unwrap();
        assert_eq!(out, "[nas]\nhost = \"x\"\n");
    }

    #[test]
    fn creates_missing_tables() {
        let out = edit_text(
            "",
            "input.keyboard",
            &[("up", EditValue::StrList(vec!["W".into()]))],
        )
        .unwrap();
        let doc: toml::Table = toml::from_str(&out).unwrap();
        assert_eq!(doc["input"]["keyboard"]["up"][0].as_str(), Some("W"));
    }

    #[test]
    fn default_file_round_trips() {
        let out = edit_text(
            DEFAULT_CONFIG_TOML,
            "general",
            &[("start_mode", EditValue::Str("console".into()))],
        )
        .unwrap();
        assert_eq!(out.lines().count(), DEFAULT_CONFIG_TOML.lines().count());
        assert!(out.contains("start_mode = \"console\""));
    }

    #[test]
    fn set_values_writes_valid_changes_and_refuses_invalid_ones() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        set_values(
            &file,
            "input",
            &[("emergency_exit_hold_ms", EditValue::Int(4000))],
        )
        .unwrap();
        let config = crate::config::load_or_init(&file).config;
        assert_eq!(config.input.emergency_exit_hold_ms, 4000);
        let err = set_values(
            &file,
            "input",
            &[("emergency_exit_hold_ms", EditValue::Int(10))],
        );
        assert!(matches!(err, Err(StorageError::InvalidEdit(_))));
        let config = crate::config::load_or_init(&file).config;
        assert_eq!(config.input.emergency_exit_hold_ms, 4000, "file unchanged");
    }
}
