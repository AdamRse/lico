//! Round trip against a real NAS, run by hand (ignored by default):
//! `LICO_NAS_HOST=<ssh host or alias> [LICO_NAS_DIR=lico-test] cargo test -p sync --test real_nas -- --ignored --nocapture`
//! Writes only inside `LICO_NAS_DIR` (relative to the SSH user's home); delete it afterwards.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::services::{RemoteStorage, TransferOptions};
use sync::{RsyncRemote, RsyncSettings, SystemRunner};

#[test]
#[ignore = "needs a real NAS: set LICO_NAS_HOST"]
fn round_trip_on_a_real_nas() {
    let Ok(host) = std::env::var("LICO_NAS_HOST") else {
        panic!("set LICO_NAS_HOST");
    };
    let dir = std::env::var("LICO_NAS_DIR").unwrap_or_else(|_| "lico-test".into());
    let remote = RsyncRemote {
        settings: RsyncSettings::new(host),
        runner: Arc::new(SystemRunner::default()),
    };
    let started = std::time::Instant::now();
    remote.check().unwrap();
    println!("check: {:?}", started.elapsed());

    let tmp = tempfile::tempdir().unwrap();
    let pc = tmp.path().join("pc");
    fs::create_dir_all(pc.join("sub dir")).unwrap();
    fs::write(pc.join("big.bin"), vec![7u8; 4 << 20]).unwrap();
    fs::write(pc.join("sub dir/it's.txt"), "hello").unwrap();
    let target = Path::new(&dir).join("rsync round trip");

    let dry = remote
        .push(&pc, &target, TransferOptions { dry_run: true }, &mut |_| {})
        .unwrap();
    println!("dry run: {dry:?}");
    assert_eq!(dry.files, 2);
    let started = std::time::Instant::now();
    let mut last = None;
    let report = remote
        .push(&pc, &target, TransferOptions::default(), &mut |p| {
            last = Some(p)
        })
        .unwrap();
    println!(
        "push: {report:?} in {:?}, last progress {last:?}",
        started.elapsed()
    );
    assert_eq!(report.files, 2);
    let entries = remote.list(&target).unwrap();
    println!("list: {entries:?}");
    assert_eq!(entries.len(), 2);

    let back = tmp.path().join("back");
    remote
        .pull(&target, &back, TransferOptions::default(), &mut |_| {})
        .unwrap();
    assert_eq!(
        fs::read_to_string(back.join("sub dir/it's.txt")).unwrap(),
        "hello"
    );
    assert_eq!(fs::metadata(back.join("big.bin")).unwrap().len(), 4 << 20);
    remote
        .delete(&[target.join("big.bin"), PathBuf::from(&dir).join("none")])
        .unwrap();
    assert_eq!(remote.list(&target).unwrap().len(), 1);
}
