//! Tests of the GE-Proton rules, on the real releases of the end of 2026.

use super::*;
use crate::model::SourceId;
use crate::model::date::parse_utc;

const RULES: Rules = Rules {
    min_age: Duration::from_secs(7 * 86_400),
    change_every: Duration::from_secs(30 * 86_400),
};

fn day(date: &str) -> SystemTime {
    parse_utc(&format!("{date}T12:00:00Z")).unwrap()
}

fn release(name: &str, date: &str) -> Release {
    Release {
        name: name.into(),
        published: day(date),
        stable: true,
        withdrawn: false,
        asset: Some(Asset {
            url: "u".into(),
            checksum_url: "c".into(),
            size: 1,
        }),
    }
}

/// 11-18 and 11-15 were withdrawn by their author.
fn releases() -> Vec<Release> {
    let mut all = vec![
        release("GE-Proton11-19", "2026-12-14"),
        release("GE-Proton11-18", "2026-12-12"),
        release("GE-Proton11-17", "2026-12-06"),
        release("GE-Proton11-9", "2026-10-14"),
        release("GE-Proton10-34", "2026-03-23"),
    ];
    all[1].withdrawn = true;
    all
}

fn next(all: &[Release], current: Option<(&str, &str)>, now: &str) -> Option<String> {
    let current = current.map(|(name, since)| (name, day(since)));
    next_build(all, current, RULES, day(now)).map(|r| r.name.clone())
}

#[test]
fn versions_compare_as_numbers_and_names_are_strict() {
    let v = |n: &str| BuildVersion::parse(n);
    assert!(v("GE-Proton11-19") > v("GE-Proton11-9"));
    assert!(v("GE-Proton11-1") > v("GE-Proton10-34"));
    for bad in [
        "11.0-100",
        "GE-Proton-latest",
        "GE-Proton11",
        "GE-Proton11-19-x86_64",
        "GE-Proton11-+1",
        "GE-Proton11-1/..",
    ] {
        assert_eq!(v(bad), None, "{bad}");
    }
}

#[test]
fn takes_the_newest_trusted_release() {
    let all = releases();
    assert_eq!(
        next(&all, None, "2026-12-23").as_deref(),
        Some("GE-Proton11-19")
    );
    // 11-19 too young, 11-18 withdrawn.
    assert_eq!(
        next(&all, None, "2026-12-20").as_deref(),
        Some("GE-Proton11-17")
    );
    let mut odd = releases();
    odd[0].stable = false;
    odd[2].asset = None;
    assert_eq!(
        next(&odd, None, "2026-12-23").as_deref(),
        Some("GE-Proton11-9")
    );
    assert_eq!(next(&[], None, "2026-12-23"), None);
    // A PC with a wrong clock waits.
    assert_eq!(next(&all, None, "2020-01-01"), None);
}

#[test]
fn changes_at_most_every_30_days_unless_withdrawn() {
    let mut all = releases();
    let current = Some(("GE-Proton11-17", "2026-12-13"));
    assert_eq!(next(&all, current, "2026-12-23"), None);
    assert_eq!(
        next(&all, current, "2027-01-12").as_deref(),
        Some("GE-Proton11-19")
    );
    let newest = Some(("GE-Proton11-19", "2026-12-01"));
    assert_eq!(next(&all, newest, "2027-03-01"), None);
    // Withdrawn after it was installed: left at once, even for an older one.
    all[0].withdrawn = true;
    let newest = Some(("GE-Proton11-19", "2026-12-22"));
    assert_eq!(
        next(&all, newest, "2026-12-23").as_deref(),
        Some("GE-Proton11-17")
    );
    // No longer listed: nothing is known against it.
    let old = Some(("GE-Proton9-1", "2026-12-22"));
    assert_eq!(next(&all, old, "2026-12-23"), None);
}

#[test]
fn reads_withdrawal_warnings_only() {
    for notes in [
        "BUG: Has a severe rendering bug in DXVK. do not use.",
        "things broken related to those in this version. Do not use. I will post",
        "**DO NOT USE**\r\nfixed next",
        "Please don’t use this version!",
        "Do not use it",
        "do not use this build, wait for the next",
    ] {
        assert!(withdrawn(notes), "{notes}");
    }
    for notes in [
        "",
        "Fixed the broken shaders from 11-15",
        "Do not use PROTON_NO_D8VK with it",
        "do not use the wayland driver on NVIDIA",
        "games that do not use this API",
        "deprecated protonfixes removed",
    ] {
        assert!(!withdrawn(notes), "{notes}");
    }
}

#[test]
fn copies_a_prefix_once_per_change() {
    let (old, new) = ("GE-Proton10-34", "GE-Proton11-19");
    let copy = |build, before| Some(CopyOf { build, before });
    assert!(!needs_copy(new, new, None));
    assert!(needs_copy(old, new, None));
    // Heroic started the game with its own build, then lico again.
    assert!(!needs_copy(old, new, copy(old, new)));
    // Pinned back to the older build without restoring: the clean copy stays.
    assert!(!needs_copy(new, old, copy(old, new)));
    // After going back, the copy holds the newer state: a new change needs a new copy.
    assert!(needs_copy(old, new, copy(new, old)));
    assert!(needs_copy(new, "GE-Proton12-1", copy(old, new)));
    // Prefix last used by something else.
    assert!(needs_copy("9.0-200", new, copy(old, new)));
}

#[test]
fn keeps_needed_builds_and_remembers_choices() {
    let installed: Vec<String> = ["a", "b", "c"].map(String::from).into();
    let needed = BTreeSet::from(["a".to_owned(), "x".to_owned()]);
    assert_eq!(unused(&installed, &needed), ["b", "c"]);

    let mut game = Game::new(SourceId::GOG, "1", "G");
    assert_eq!(pinned(&game), None);
    set_pinned(&mut game, Some("GE-Proton11-17"));
    assert_eq!(pinned(&game), Some("GE-Proton11-17"));
    set_pinned(&mut game, None);
    assert_eq!(pinned(&game), None);
}
