//! Labels used to sort and filter the library, and the rules merging automatic and manual ones.
//! Rules: names compare case/space-insensitively; the user always wins over scanners
//! (manual labels survive rescans, labels the user removed are not re-added automatically).

use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// Who set the label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LabelKind {
    /// Set by a scanner or metadata source; replaced on each rescan.
    Auto,
    /// Set by the user; never touched by rescans.
    Manual,
}

/// A label attached to a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    /// Display name, whitespace-normalized.
    pub name: String,
    pub kind: LabelKind,
}

impl Label {
    /// Comparison key (see `label_key`).
    pub fn key(&self) -> String {
        key(&self.name)
    }
}

/// Normalized display name: trimmed, inner whitespace collapsed to one space.
fn clean(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comparison key of a label name: cleaned and lowercased (`"  Rogue  Like"` → `"rogue like"`).
pub fn label_key(name: &str) -> String {
    key(name)
}

fn key(name: &str) -> String {
    clean(name).to_lowercase()
}

/// The labels of one game, enforcing the merge rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelSet {
    labels: BTreeMap<String, Label>,
    /// Keys of automatic labels removed by the user: future rescans must not re-add them.
    suppressed: BTreeSet<String>,
}

impl LabelSet {
    /// Replaces all automatic labels with `names` (result of a rescan). Manual labels and
    /// user suppressions are kept.
    pub fn set_auto<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        self.labels.retain(|_, l| l.kind == LabelKind::Manual);
        for name in names {
            let k = key(name);
            if k.is_empty() || self.suppressed.contains(&k) || self.labels.contains_key(&k) {
                continue;
            }
            let label = Label {
                name: clean(name),
                kind: LabelKind::Auto,
            };
            self.labels.insert(k, label);
        }
    }

    /// Adds a user label. An existing automatic label with the same name becomes manual.
    /// Returns `false` if the name is blank.
    pub fn add_manual(&mut self, name: &str) -> bool {
        let k = key(name);
        if k.is_empty() {
            return false;
        }
        self.suppressed.remove(&k);
        let label = Label {
            name: clean(name),
            kind: LabelKind::Manual,
        };
        self.labels.insert(k, label);
        true
    }

    /// Removes a label on user request. Removing an automatic label suppresses it for future rescans.
    /// Returns `false` if the game had no such label.
    pub fn remove(&mut self, name: &str) -> bool {
        let k = key(name);
        match self.labels.remove(&k) {
            Some(label) => {
                if label.kind == LabelKind::Auto {
                    self.suppressed.insert(k);
                }
                true
            }
            None => false,
        }
    }

    /// Whether the game has this label (case/space-insensitive).
    pub fn contains(&self, name: &str) -> bool {
        self.labels.contains_key(&key(name))
    }

    /// Labels sorted by comparison key.
    pub fn iter(&self) -> impl Iterator<Item = &Label> {
        self.labels.values()
    }

    /// Keys of suppressed automatic labels (to persist them).
    pub fn suppressed(&self) -> impl Iterator<Item = &str> {
        self.suppressed.iter().map(String::as_str)
    }

    /// Restores a suppression read back from storage.
    pub fn suppress(&mut self, name: &str) {
        let k = key(name);
        if !k.is_empty() {
            self.labels.remove(&k);
            self.suppressed.insert(k);
        }
    }

    /// Number of labels.
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    /// Whether there is no label.
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(set: &LabelSet) -> Vec<(&str, LabelKind)> {
        set.iter().map(|l| (l.name.as_str(), l.kind)).collect()
    }

    #[test]
    fn names_are_normalized_and_deduplicated() {
        let mut set = LabelSet::default();
        set.set_auto(["  Action   RPG ", "action rpg", "", "   "]);
        assert_eq!(names(&set), vec![("Action RPG", LabelKind::Auto)]);
        assert!(set.contains("ACTION rpg"));
    }

    #[test]
    fn rescan_replaces_auto_but_keeps_manual() {
        let mut set = LabelSet::default();
        set.set_auto(["Steam", "RPG"]);
        set.add_manual("Favoris");
        set.set_auto(["Steam", "Action"]);
        assert_eq!(
            names(&set),
            vec![
                ("Action", LabelKind::Auto),
                ("Favoris", LabelKind::Manual),
                ("Steam", LabelKind::Auto),
            ]
        );
    }

    #[test]
    fn manual_overrides_auto_with_same_name() {
        let mut set = LabelSet::default();
        set.set_auto(["rpg"]);
        set.add_manual("RPG");
        set.set_auto([]);
        assert_eq!(names(&set), vec![("RPG", LabelKind::Manual)]);
    }

    #[test]
    fn removed_auto_label_is_not_readded_by_rescan() {
        let mut set = LabelSet::default();
        set.set_auto(["Steam", "Demo"]);
        assert!(set.remove("demo"));
        set.set_auto(["Steam", "Demo"]);
        assert!(!set.contains("Demo"));
        assert_eq!(set.suppressed().collect::<Vec<_>>(), vec!["demo"]);
    }

    #[test]
    fn adding_manually_lifts_suppression() {
        let mut set = LabelSet::default();
        set.suppress("Demo");
        set.add_manual("Demo");
        set.set_auto(["Demo"]);
        assert_eq!(names(&set), vec![("Demo", LabelKind::Manual)]);
        assert_eq!(set.suppressed().count(), 0);
    }

    #[test]
    fn removing_manual_label_does_not_suppress() {
        let mut set = LabelSet::default();
        set.add_manual("Coop");
        assert!(set.remove("coop"));
        assert!(!set.remove("coop"));
        set.set_auto(["Coop"]);
        assert_eq!(names(&set), vec![("Coop", LabelKind::Auto)]);
    }

    #[test]
    fn blank_manual_label_is_rejected() {
        let mut set = LabelSet::default();
        assert!(!set.add_manual("   "));
        assert!(set.is_empty());
    }
}
