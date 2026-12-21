//! User edits of labels across the library: set/unset a label on one game, rename or delete a
//! label everywhere (smart filters follow). The `LabelSet` rules apply: removing an automatic
//! label suppresses it for future rescans; renaming makes the new name a manual label.

use crate::error::CoreResult;
use crate::model::{GameId, Tag, label_key};

use super::{FilterRepository, GameRepository};

/// Adds (`on`) or removes the label `name` on one game. Returns `false` when nothing changed
/// (unknown game, blank name, label already in that state).
pub fn set_label(repo: &dyn GameRepository, id: &GameId, name: &str, on: bool) -> CoreResult<bool> {
    let Some(mut game) = repo.game(id)? else {
        return Ok(false);
    };
    let changed = if on {
        !game.labels.contains(name) && game.labels.add_manual(name)
    } else {
        game.labels.remove(name)
    };
    if changed {
        repo.upsert_game(&game)?;
    }
    Ok(changed)
}

/// Renames label `old` to `new` on every game and in the smart filters. Returns how many games
/// changed. A blank `new` does nothing; a case-only rename just changes the spelling.
pub fn rename_label(
    games: &dyn GameRepository,
    filters: &dyn FilterRepository,
    old: &str,
    new: &str,
) -> CoreResult<usize> {
    if label_key(new).is_empty() {
        return Ok(0);
    }
    let mut changed = 0;
    for mut game in games
        .games()?
        .into_iter()
        .filter(|g| g.labels.contains(old))
    {
        game.labels.remove(old);
        game.labels.add_manual(new);
        games.upsert_game(&game)?;
        changed += 1;
    }
    let (old_tag, new_tag) = (Tag::label(old), Tag::label(new));
    if old_tag != new_tag {
        let mut list = filters.smart_filters()?;
        let before = list.clone();
        list.iter_mut()
            .for_each(|f| f.rename_tag(&old_tag, &new_tag));
        if list != before {
            filters.set_smart_filters(&list)?;
        }
    }
    Ok(changed)
}

/// Removes label `name` from every game and from the smart filters. Returns how many games
/// changed.
pub fn delete_label(
    games: &dyn GameRepository,
    filters: &dyn FilterRepository,
    name: &str,
) -> CoreResult<usize> {
    let mut changed = 0;
    for mut game in games.games()? {
        if game.labels.remove(name) {
            games.upsert_game(&game)?;
            changed += 1;
        }
    }
    let tag = Tag::label(name);
    let mut list = filters.smart_filters()?;
    let mut used = false;
    for filter in &mut list {
        used |= filter.remove_tag(&tag);
    }
    if used {
        filters.set_smart_filters(&list)?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Game, LabelKind, SmartFilter, SourceId};
    use crate::testing::MemoryRepos;

    fn repo() -> MemoryRepos {
        let repo = MemoryRepos::default();
        let mut a = Game::new(SourceId::EMULATOR, "a", "A");
        a.labels.set_auto(["Europe"]);
        let mut b = Game::new(SourceId::STEAM, "b", "B");
        b.labels.add_manual("europe");
        repo.upsert_game(&a).unwrap();
        repo.upsert_game(&b).unwrap();
        repo.set_smart_filters(&[SmartFilter {
            name: "EU".into(),
            include: vec![Tag::label("Europe")],
            ..SmartFilter::default()
        }])
        .unwrap();
        repo
    }

    fn game(repo: &MemoryRepos, id: &str) -> Game {
        let id = GameId::parse(id).unwrap();
        repo.game(&id).unwrap().unwrap()
    }

    #[test]
    fn set_and_unset_one_game() {
        let repo = repo();
        let id = GameId::parse("steam:b").unwrap();
        assert!(set_label(&repo, &id, "Favori", true).unwrap());
        assert!(!set_label(&repo, &id, "favori", true).unwrap());
        assert!(game(&repo, "steam:b").labels.contains("Favori"));
        assert!(set_label(&repo, &id, "FAVORI", false).unwrap());
        assert!(!set_label(&repo, &id, "Favori", false).unwrap());
        let unknown = GameId::parse("steam:zz").unwrap();
        assert!(!set_label(&repo, &unknown, "x", true).unwrap());
    }

    #[test]
    fn unsetting_an_auto_label_suppresses_it() {
        let repo = repo();
        let id = GameId::parse("emulator:a").unwrap();
        assert!(set_label(&repo, &id, "Europe", false).unwrap());
        assert_eq!(
            game(&repo, "emulator:a")
                .labels
                .suppressed()
                .collect::<Vec<_>>(),
            ["europe"]
        );
    }

    #[test]
    fn rename_everywhere_including_filters() {
        let repo = repo();
        assert_eq!(rename_label(&repo, &repo, "EUROPE", "PAL").unwrap(), 2);
        let a = game(&repo, "emulator:a");
        let pal: Vec<_> = a.labels.iter().map(|l| (l.name.as_str(), l.kind)).collect();
        assert_eq!(pal, [("PAL", LabelKind::Manual)]);
        assert_eq!(
            repo.smart_filters().unwrap()[0].include,
            [Tag::label("pal")]
        );
        assert_eq!(rename_label(&repo, &repo, "PAL", "  ").unwrap(), 0);
    }

    #[test]
    fn delete_everywhere_including_filters() {
        let repo = repo();
        assert_eq!(delete_label(&repo, &repo, "europe").unwrap(), 2);
        assert!(game(&repo, "steam:b").labels.is_empty());
        assert!(repo.smart_filters().unwrap()[0].include.is_empty());
        assert_eq!(delete_label(&repo, &repo, "europe").unwrap(), 0);
    }
}
