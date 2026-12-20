//! Game metadata and artwork returned by `MetadataSource`s, and the rule merging a priority chain.
//! Rule: for each field, the first source (highest priority) that provides it wins.

/// Kind of artwork, matching the places the UI shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArtworkKind {
    /// Portrait cover (library grid).
    Cover,
    /// Wide background image (game page).
    Hero,
    /// Transparent title logo.
    Logo,
    Icon,
}

/// Where an artwork can be loaded from: local path or remote URL (cached by the metadata crate).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artwork {
    pub kind: ArtworkKind,
    pub location: String,
}

/// Metadata of a game; every field is optional because sources are partial.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub artwork: Vec<Artwork>,
}

impl Metadata {
    /// Fills the fields still missing in `self` from `lower` (a lower-priority source).
    /// Artwork is merged per kind.
    pub fn fill_from(&mut self, lower: Metadata) {
        if self.title.is_none() {
            self.title = lower.title;
        }
        if self.description.is_none() {
            self.description = lower.description;
        }
        if self.genres.is_empty() {
            self.genres = lower.genres;
        }
        for art in lower.artwork {
            if !self.artwork.iter().any(|a| a.kind == art.kind) {
                self.artwork.push(art);
            }
        }
    }

    /// Location of the artwork of this kind, if any.
    pub fn artwork(&self, kind: ArtworkKind) -> Option<&str> {
        self.artwork
            .iter()
            .find(|a| a.kind == kind)
            .map(|a| a.location.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(kind: ArtworkKind, location: &str) -> Artwork {
        Artwork {
            kind,
            location: location.into(),
        }
    }

    #[test]
    fn higher_priority_fields_win() {
        let mut top = Metadata {
            title: Some("Mine".into()),
            artwork: vec![art(ArtworkKind::Cover, "/my/cover.png")],
            ..Metadata::default()
        };
        top.fill_from(Metadata {
            title: Some("Theirs".into()),
            description: Some("desc".into()),
            genres: vec!["RPG".into()],
            artwork: vec![
                art(ArtworkKind::Cover, "https://x/cover.png"),
                art(ArtworkKind::Hero, "https://x/hero.png"),
            ],
        });
        assert_eq!(top.title.as_deref(), Some("Mine"));
        assert_eq!(top.description.as_deref(), Some("desc"));
        assert_eq!(top.genres, vec!["RPG"]);
        assert_eq!(top.artwork(ArtworkKind::Cover), Some("/my/cover.png"));
        assert_eq!(top.artwork(ArtworkKind::Hero), Some("https://x/hero.png"));
        assert_eq!(top.artwork(ArtworkKind::Logo), None);
    }
}
