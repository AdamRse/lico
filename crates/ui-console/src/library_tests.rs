//! Tests of the console library view model.

use std::time::{Duration, SystemTime};

use super::*;

fn entry(source: SourceId, id: &str, last: Option<u64>) -> Entry {
    Entry {
        game: Game::new(source, id, format!("Game {id}")),
        stats: PlayStats {
            sessions: u32::from(last.is_some()),
            total: Duration::ZERO,
            last_played: last.map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s)),
        },
    }
}

fn sample() -> Library {
    Library::new(vec![
        entry(SourceId::NATIVE, "a", Some(10)),
        entry(SourceId::new("lutris"), "b", None),
        entry(SourceId::STEAM, "c", Some(30)),
        entry(SourceId::STEAM, "d", None),
    ])
}

fn views(smart: Vec<SmartFilter>) -> Views {
    Views {
        smart,
        sort: SortOrder::Name,
        tags: TagContext {
            now: SystemTime::UNIX_EPOCH + Duration::from_secs(40),
            recent: Duration::from_secs(15),
        },
    }
}

/// Sample with labels: a = Coop, c = Coop + Done.
fn labelled() -> Vec<Entry> {
    let mut entries = sample().entries;
    entries[0].game.labels.add_manual("Coop");
    entries[2].game.labels.add_manual("coop");
    entries[2].game.labels.set_auto(["Done"]);
    entries
}

#[test]
fn filters_list_known_sources_first() {
    let lib = sample();
    assert_eq!(
        lib.filters,
        vec![
            Filter::All,
            Filter::Source(SourceId::STEAM),
            Filter::Source(SourceId::NATIVE),
            Filter::Source(SourceId::new("lutris")),
        ]
    );
    assert_eq!(lib.visible, vec![0, 1, 2, 3]);
}

#[test]
fn filter_keeps_matching_games() {
    let mut lib = sample();
    lib.set_filter(1);
    assert_eq!(lib.visible, vec![2, 3]);
    lib.set_filter(99);
    assert_eq!(lib.active_filter, 3);
    assert_eq!(lib.visible, vec![1]);
}

#[test]
fn recents_most_recent_first_and_capped() {
    assert_eq!(sample().recents, vec![2, 0]);
    let many = (0..10)
        .map(|i| entry(SourceId::STEAM, &i.to_string(), Some(i)))
        .collect();
    let lib = Library::new(many);
    assert_eq!(lib.recents.len(), RECENT_COUNT);
    assert_eq!(lib.recents[0], 9);
}

#[test]
fn smart_filters_come_after_all_and_may_set_the_sort() {
    let coop = SmartFilter {
        name: "Coop".into(),
        include: vec![Tag::label("coop")],
        exclude: vec![Tag::label("done")],
        sort: Some(SortOrder::LastPlayed),
    };
    let mut lib = Library::with_views(labelled(), views(vec![coop]));
    assert_eq!(lib.filters[1], Filter::Smart(0));
    assert_eq!(lib.set_filter(1), Some(SortOrder::LastPlayed));
    assert_eq!(lib.visible, vec![0]);
    assert_eq!(lib.set_filter(1), None, "already in that order");
}

#[test]
fn ticked_tags_narrow_the_chip_and_sort_applies() {
    let mut lib = Library::with_views(labelled(), views(Vec::new()));
    assert_eq!(
        lib.panel_tags(),
        vec![
            Tag::NeverPlayed,
            Tag::RecentlyPlayed,
            Tag::label("coop"),
            Tag::label("done")
        ]
    );
    lib.toggle_tag(&Tag::label("coop"));
    assert_eq!(lib.visible, vec![0, 2]);
    lib.toggle_tag(&Tag::RecentlyPlayed);
    assert_eq!(lib.visible, vec![2], "played at 30, now 40, window 15");
    lib.toggle_tag(&Tag::RecentlyPlayed);
    lib.set_sort(SortOrder::LastPlayed);
    assert_eq!(lib.visible, vec![2, 0]);
    lib.set_filter(1); // steam
    assert_eq!(lib.visible, vec![2]);
    lib.clear_tags();
    assert_eq!(lib.visible, vec![2, 3]);
}

#[test]
fn reload_keeps_chip_tags_and_sort() {
    let smart = SmartFilter {
        name: "Coop".into(),
        include: vec![Tag::label("coop")],
        ..SmartFilter::default()
    };
    let mut lib = Library::with_views(labelled(), views(vec![smart.clone()]));
    lib.set_filter(3); // native
    lib.set_sort(SortOrder::Added);
    lib.toggle_tag(&Tag::label("coop"));
    let mut fewer = labelled();
    fewer.remove(1);
    // A new smart filter shifts the chips: the native chip is found again by identity.
    let other = SmartFilter {
        name: "Other".into(),
        ..SmartFilter::default()
    };
    lib.reload(fewer, views(vec![smart, other]));
    assert_eq!(
        lib.filters[lib.active_filter],
        Filter::Source(SourceId::NATIVE)
    );
    assert_eq!(lib.sort, SortOrder::Added);
    assert_eq!(lib.selected, vec![Tag::label("coop")]);
    assert_eq!(lib.visible, vec![0]);
}

#[test]
fn monogram_takes_two_initials() {
    assert_eq!(monogram("Hollow Lantern"), "HL");
    assert_eq!(monogram("portal"), "P");
    assert_eq!(monogram("Half-Life: Alyx"), "HL");
    assert_eq!(monogram("  "), "");
}
