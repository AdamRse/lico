//! Smart filter editor rules: the tags offered (play states, sources and labels of the
//! library, plus any tag the filter already uses), each set to ignored / with / without, an
//! optional sort, and validation into a `SmartFilter`. Pure (no Slint, no I/O).

use lico_core::model::{Game, SmartFilter, SortOrder, SourceId, Tag, label_uses};

/// How the filter uses a tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TagState {
    #[default]
    Ignored,
    /// The game must have it.
    With,
    /// The game must not have it.
    Without,
}

impl TagState {
    /// Index in the editor's choice list.
    pub fn index(self) -> usize {
        match self {
            Self::Ignored => 0,
            Self::With => 1,
            Self::Without => 2,
        }
    }

    /// Inverse of `index` (unknown = ignored).
    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::With,
            2 => Self::Without,
            _ => Self::Ignored,
        }
    }
}

/// A tag offered in the editor, with its display name when it is a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagChoice {
    pub tag: Tag,
    /// Label display name (empty for other tags).
    pub name: String,
    pub state: TagState,
}

/// Why the filter cannot be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormError {
    NoName,
    /// Another smart filter has this name.
    DuplicateName,
    /// No tag set to "with" or "without".
    NoTag,
}

/// Fields of the editor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilterForm {
    pub name: String,
    pub tags: Vec<TagChoice>,
    /// 0 = keep the current sort, then `SortOrder::ALL` in order.
    pub sort: usize,
}

impl FilterForm {
    /// Form for `filter` (or a new one) with every tag of `games` offered.
    pub fn new(games: &[Game], filter: Option<&SmartFilter>) -> Self {
        let mut tags: Vec<TagChoice> = offered(games)
            .into_iter()
            .map(|(tag, name)| TagChoice {
                tag,
                name,
                state: TagState::Ignored,
            })
            .collect();
        let Some(filter) = filter else {
            return Self {
                tags,
                ..Self::default()
            };
        };
        let used = filter
            .include
            .iter()
            .map(|t| (t, TagState::With))
            .chain(filter.exclude.iter().map(|t| (t, TagState::Without)));
        for (tag, state) in used {
            match tags.iter_mut().find(|c| c.tag == *tag) {
                Some(choice) => choice.state = state,
                // A label no game carries anymore: still shown so it can be removed.
                None => tags.push(TagChoice {
                    tag: tag.clone(),
                    name: match tag {
                        Tag::Label(key) => key.clone(),
                        _ => String::new(),
                    },
                    state,
                }),
            }
        }
        let sort = filter
            .sort
            .and_then(|s| SortOrder::ALL.iter().position(|o| *o == s))
            .map_or(0, |i| i + 1);
        Self {
            name: filter.name.clone(),
            tags,
            sort,
        }
    }

    /// Validates the form; `others` are the names of the other smart filters.
    pub fn to_filter(&self, others: &[&str]) -> Result<SmartFilter, FormError> {
        let name = self.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(FormError::NoName);
        }
        if others
            .iter()
            .any(|o| o.to_lowercase() == name.to_lowercase())
        {
            return Err(FormError::DuplicateName);
        }
        let pick = |state| {
            self.tags
                .iter()
                .filter(|c| c.state == state)
                .map(|c| c.tag.clone())
                .collect::<Vec<_>>()
        };
        let (include, exclude) = (pick(TagState::With), pick(TagState::Without));
        if include.is_empty() && exclude.is_empty() {
            return Err(FormError::NoTag);
        }
        let sort = self
            .sort
            .checked_sub(1)
            .and_then(|i| SortOrder::ALL.get(i).copied());
        Ok(SmartFilter {
            name,
            include,
            exclude,
            sort,
        })
    }
}

/// Play states, sources present (known order) and labels of the library.
fn offered(games: &[Game]) -> Vec<(Tag, String)> {
    let mut sources: Vec<SourceId> = games.iter().map(|g| g.source.clone()).collect();
    sources.sort();
    sources.dedup();
    [Tag::NeverPlayed, Tag::RecentlyPlayed]
        .into_iter()
        .map(|t| (t, String::new()))
        .chain(sources.into_iter().map(|s| (Tag::Source(s), String::new())))
        .chain(
            label_uses(games)
                .into_iter()
                .map(|l| (l.tag(), l.name.clone())),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn games() -> Vec<Game> {
        let mut a = Game::new(SourceId::STEAM, "a", "A");
        a.labels.add_manual("Coop");
        let b = Game::new(SourceId::GOG, "b", "B");
        vec![a, b]
    }

    #[test]
    fn new_form_offers_play_states_sources_and_labels() {
        let form = FilterForm::new(&games(), None);
        let tags: Vec<Tag> = form.tags.iter().map(|c| c.tag.clone()).collect();
        assert_eq!(
            tags,
            [
                Tag::NeverPlayed,
                Tag::RecentlyPlayed,
                Tag::Source(SourceId::GOG),
                Tag::Source(SourceId::STEAM),
                Tag::label("coop"),
            ]
        );
        assert_eq!(form.tags[4].name, "Coop");
        assert_eq!(form.to_filter(&[]), Err(FormError::NoName));
    }

    #[test]
    fn round_trip_with_sort_and_missing_label() {
        let filter = SmartFilter {
            name: "Coop to finish".into(),
            include: vec![Tag::label("coop"), Tag::Source(SourceId::STEAM)],
            exclude: vec![Tag::label("finished")],
            sort: Some(SortOrder::PlayTime),
        };
        let form = FilterForm::new(&games(), Some(&filter));
        assert_eq!(form.sort, 3);
        assert_eq!(form.tags.last().map(|c| c.name.as_str()), Some("finished"));
        let back = form.to_filter(&["Other"]).unwrap();
        assert_eq!(
            back.include,
            [Tag::Source(SourceId::STEAM), Tag::label("coop")]
        );
        assert_eq!(back.exclude, filter.exclude);
        assert_eq!(back.sort, filter.sort);
    }

    #[test]
    fn validation() {
        let mut form = FilterForm::new(&games(), None);
        form.name = "  My   games ".into();
        assert_eq!(form.to_filter(&[]), Err(FormError::NoTag));
        form.tags[0].state = TagState::from_index(2);
        assert_eq!(form.to_filter(&["MY GAMES"]), Err(FormError::DuplicateName));
        let filter = form.to_filter(&[]).unwrap();
        assert_eq!(filter.name, "My games");
        assert_eq!(filter.exclude, [Tag::NeverPlayed]);
        assert_eq!(filter.sort, None);
        assert_eq!(TagState::Without.index(), 2);
    }
}
