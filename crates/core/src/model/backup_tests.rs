//! Tests of the backup rules: what is sent, removed, kept, and when the user is asked.

use super::*;

fn files(list: &[(&str, u64)]) -> Vec<BackupFile> {
    list.iter()
        .map(|(name, size)| BackupFile {
            name: (*name).into(),
            size: *size,
        })
        .collect()
}

fn copy_of(send: &[&str], remove: &[&str]) -> BackupPlan {
    let own = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect();
    BackupPlan::Copy {
        send: own(send),
        remove: own(remove),
    }
}

fn reason(plan: BackupPlan) -> ConflictReason {
    match plan {
        BackupPlan::Ask(conflict) => conflict.reason,
        other => panic!("{other:?}"),
    }
}

const GAME: &str = "setup_reanimal_2.0_(20).exe";
const PART: &str = "setup_reanimal_2.0_(20)-1.bin";
const DLC: &str = "setup_reanimal_red_flags_2.0_(20).exe";
const OLD: &str = "setup_reanimal_1.0_(10).exe";
const OLD_PART: &str = "setup_reanimal_1.0_(10)-1.bin";
const OLD_DLC: &str = "setup_reanimal_red_flags_1.0_(10).exe";

fn pc() -> Vec<BackupFile> {
    files(&[(DLC, 3), (PART, 9), (GAME, 1)])
}

#[test]
fn a_new_game_is_sent_whole_then_nothing_more() {
    let plan = plan_installers(&pc(), &files(&[("readme.txt", 1)]));
    assert_eq!(plan, copy_of(&[PART, GAME, DLC], &[]));
    assert_eq!(plan_installers(&pc(), &pc()), BackupPlan::UpToDate);
}

#[test]
fn the_same_version_only_gets_what_it_lacks() {
    // An interrupted backup, or an add-on bought later.
    let nas = files(&[(GAME, 1)]);
    assert_eq!(plan_installers(&pc(), &nas), copy_of(&[PART, DLC], &[]));
    // The NAS may have more add-ons.
    let game = files(&[(GAME, 1), (PART, 9)]);
    assert_eq!(plan_installers(&game, &pc()), BackupPlan::UpToDate);
}

#[test]
fn a_newer_version_replaces_the_old_one() {
    let nas = files(&[(OLD, 1), (OLD_PART, 8), (OLD_DLC, 3), ("notes.txt", 1)]);
    let plan = plan_installers(&pc(), &nas);
    assert_eq!(plan, copy_of(&[PART, GAME, DLC], &[OLD, OLD_PART, OLD_DLC]));
    // Interrupted before the end: goes on.
    let mut half = nas.clone();
    half.extend(files(&[(GAME, 1), (PART, 9)]));
    assert_eq!(
        plan_installers(&pc(), &half),
        copy_of(&[DLC], &[OLD, OLD_PART, OLD_DLC])
    );
}

#[test]
fn a_newer_version_on_the_nas_is_kept() {
    let old = files(&[(OLD, 1), (OLD_PART, 8), (OLD_DLC, 3)]);
    let kept = BackupPlan::NasNewer("2.0 (20)".into());
    assert_eq!(plan_installers(&old, &pc()), kept);
}

#[test]
fn losing_an_addon_is_asked() {
    let nas = files(&[(OLD, 1), (OLD_DLC, 3)]);
    let game = files(&[(GAME, 1), (PART, 9)]);
    let lost = ConflictReason::AddonsOnlyOnNas(vec!["Reanimal Red Flags".into()]);
    assert_eq!(reason(plan_installers(&game, &nas)), lost);
    let extra = ConflictReason::AddonsOnlyHere(vec!["Reanimal Red Flags".into()]);
    assert_eq!(reason(plan_installers(&nas, &game)), extra);
    assert_eq!(
        replace_installers(&game, &nas),
        copy_of(&[GAME, PART], &[OLD, OLD_DLC])
    );
}

#[test]
fn what_names_do_not_tell_is_asked() {
    let nas = files(&[(GAME, 1), (PART, 8)]);
    let other = ConflictReason::OtherContent(PART.into());
    assert_eq!(reason(plan_installers(&pc(), &nas)), other);
    assert_eq!(replace_installers(&pc(), &nas), copy_of(&[DLC, PART], &[]));
    let nas = files(&[("setup_reanimal_final_(20).exe", 1)]);
    // Another title: not the same game.
    assert!(matches!(
        plan_installers(&pc(), &nas),
        BackupPlan::Copy { .. }
    ));
    let nas = files(&[("setup_reanimal_2.0beta_(15).exe", 1)]);
    let order = reason(plan_installers(&pc(), &nas));
    assert_eq!(order, ConflictReason::UnknownOrder);
}

#[test]
fn archives_follow_the_same_rules() {
    let nas = |list: &[(&str, &str, u64)]| -> Vec<(BackupFile, String)> {
        list.iter()
            .map(|(name, title, size)| (files(&[(name, *size)]).remove(0), (*title).into()))
            .collect()
    };
    let mine = files(&[("Hollow-v1.5.7z", 5)]).remove(0);
    let plan = |nas: &[(BackupFile, String)]| plan_archive((&mine, "Hollow v1.5"), nas);
    let other = ("Alba.zip", "Alba", 5);
    assert_eq!(plan(&nas(&[other])), copy_of(&["Hollow-v1.5.7z"], &[]));
    let same = nas(&[("Hollow-v1.5.7z", "Hollow v1.5", 5)]);
    assert_eq!(plan(&same), BackupPlan::UpToDate);
    let old = nas(&[("Hollow-v1.4.7z", "Hollow v1.4", 5), other]);
    assert_eq!(
        plan(&old),
        copy_of(&["Hollow-v1.5.7z"], &["Hollow-v1.4.7z"])
    );
    let new = nas(&[("Hollow-v1.6.zip", "Hollow v1.6", 5)]);
    assert_eq!(plan(&new), BackupPlan::NasNewer("1.6".into()));
    let changed = nas(&[("Hollow-v1.5.7z", "Hollow v1.5", 4)]);
    assert_eq!(
        reason(plan(&changed)),
        ConflictReason::OtherContent("Hollow-v1.5.7z".into())
    );
    let unknown = nas(&[("Hollow.zip", "Hollow", 4), other]);
    assert_eq!(reason(plan(&unknown)), ConflictReason::UnknownOrder);
    assert_eq!(
        replace_archive((&mine, "Hollow v1.5"), &unknown),
        copy_of(&["Hollow-v1.5.7z"], &["Hollow.zip"])
    );
    assert_eq!(
        replace_archive((&mine, "Hollow v1.5"), &changed),
        copy_of(&["Hollow-v1.5.7z"], &[])
    );
}
