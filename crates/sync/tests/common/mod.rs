//! What every backend must do, run on a real folder of a NAS (or something playing its part):
//! `contract` sends, compares, fetches and deletes files with awkward names, and checks that no
//! copy ever replaces a newer file.
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use lico_core::model::Comparison;
use lico_core::services::{RemoteStorage, TransferOptions, TransferReport};
use sync::PARTIAL_DIR;

const COPY: TransferOptions = TransferOptions { dry_run: false };
const PREVIEW: TransferOptions = TransferOptions { dry_run: true };

fn write(path: &Path, text: &str, age_secs: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    let time = SystemTime::now() - Duration::from_secs(age_secs);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// Runs everything in folder `root` of the NAS (left there, almost empty).
pub fn contract(remote: &dyn RemoteStorage, root: &Path) {
    let tmp = tempfile::tempdir().unwrap();
    remote.check(root).unwrap();
    assert!(
        remote.list(root).unwrap().is_empty(),
        "the test file is gone"
    );

    let pc = tmp.path().join("pc saves");
    write(&pc.join("a b.txt"), &"a".repeat(3000), 5000);
    write(&pc.join("Pokémon/it's [1]*.dat"), "x", 5000);
    write(&pc.join("empty"), "", 5000);
    // More than one window of blocks, not a whole number of them.
    let big: String = "0123456789abcdef".repeat(300_000) + "end";
    write(&pc.join("big.bin"), &big, 5000);
    fs::set_permissions(pc.join("a b.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    let target = root.join("deep/My Game");

    let all = TransferReport {
        files: 4,
        bytes: 3001 + big.len() as u64,
    };
    let send = |options| remote.push(&pc, &target, options, &mut |_| {}).unwrap();
    assert_eq!(send(PREVIEW), all);
    assert!(remote.tree(&target).unwrap().is_empty(), "only a preview");
    let mut percents = Vec::new();
    let report = remote
        .push(&pc, &target, COPY, &mut |p| percents.push(p.percent))
        .unwrap();
    assert_eq!(report, all);
    assert_eq!(percents.last(), Some(&100));
    assert!(percents.is_sorted(), "{percents:?}");
    assert_eq!(send(COPY).files, 0, "nothing changed");

    let names: Vec<(String, bool)> = remote
        .list(&target)
        .unwrap()
        .into_iter()
        .map(|e| (e.name, e.is_dir))
        .collect();
    let expected = [
        ("Pokémon", true),
        ("a b.txt", false),
        ("big.bin", false),
        ("empty", false),
    ];
    let mut names: Vec<(&str, bool)> = names.iter().map(|(n, d)| (n.as_str(), *d)).collect();
    names.sort_unstable();
    assert_eq!(names, expected);
    assert!(remote.list(&root.join("nothing/here")).unwrap().is_empty());

    // Dates survive the copy both ways.
    let back = tmp.path().join("back");
    let fetch = || remote.pull(&target, &back, COPY, &mut |_| {}).unwrap();
    assert_eq!(fetch(), all);
    let nas = remote.tree(&target).unwrap();
    assert_eq!(nas.len(), 4);
    let stamps = |dir: &Path| sync::stamps(dir).unwrap();
    assert!(Comparison::of(&stamps(&pc), &nas).same());
    assert!(Comparison::of(&stamps(&back), &nas).same());
    assert_eq!(fs::read_to_string(back.join("big.bin")).unwrap(), big);
    assert!(back.join("Pokémon/it's [1]*.dat").exists());
    let mode = back.join("a b.txt").metadata().unwrap().permissions();
    assert_eq!(mode.mode() & 0o100, 0o100, "still executable");
    assert!(!back.join(PARTIAL_DIR).exists());

    // Some files of a folder only.
    let some = root.join("deep/some");
    let names = ["a b.txt".to_owned(), "big.bin".to_owned()];
    let send_some = || remote.push_files(&pc, &names, &some, &mut |_| {}).unwrap();
    assert_eq!((send_some().files, send_some().files), (2, 0));
    let mut sent: Vec<_> = remote.tree(&some).unwrap();
    sent.sort_by(|a, b| a.path.cmp(&b.path));
    let sent: Vec<_> = sent.iter().map(|f| f.path.to_str().unwrap()).collect();
    assert_eq!(sent, names);
    remote.delete(&names.map(|n| some.join(n))).unwrap();

    // The newer file wins, whichever way the copy goes.
    write(&back.join("a b.txt"), "newer here", 1000);
    assert_eq!(Comparison::of(&stamps(&back), &nas).pc_newer, 1);
    assert_eq!(fetch().files, 0, "a newer file is never replaced");
    assert_eq!(
        fs::read_to_string(back.join("a b.txt")).unwrap(),
        "newer here"
    );
    let sent = remote.push(&back, &target, COPY, &mut |_| {}).unwrap();
    assert_eq!(sent.files, 1);
    assert_eq!(send(COPY).files, 0, "the older one does not come back");
    let nas = remote.tree(&target).unwrap();
    assert_eq!(Comparison::of(&stamps(&pc), &nas).nas_newer, 1);

    // One file alone replaces what was there.
    let alone = tmp.path().join("apps/one file");
    write(&alone, "old", 0);
    remote
        .pull_file(&target.join("a b.txt"), &alone, &mut |_| {})
        .unwrap();
    assert_eq!(fs::read_to_string(&alone).unwrap(), "newer here");
    let missing = remote.pull_file(&target.join("none"), &alone, &mut |_| {});
    assert!(missing.is_err());

    // Only the files named are deleted, and their names are not patterns.
    remote
        .delete(&[
            target.join("Pokémon/it's [1]*.dat"),
            target.join("*.bin"),
            target.join("a b.txt"),
            target.join("none"),
            root.join("no folder/none"),
        ])
        .unwrap();
    let left: Vec<String> = remote
        .tree(&target)
        .unwrap()
        .iter()
        .map(|f| f.path.display().to_string())
        .collect();
    assert_eq!(left, ["big.bin", "empty"]);
    remote
        .delete(&[target.join("big.bin"), target.join("empty")])
        .unwrap();
}
