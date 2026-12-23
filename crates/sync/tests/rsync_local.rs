//! Real rsync transfers without a server: a fake `ssh` script runs the remote command locally
//! inside a temporary "NAS home". Checks the arguments really work with rsync (quoting, folder
//! creation, listing, dry run, progress, delete). Skipped when rsync is not installed.
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::services::{RemoteStorage, TransferOptions};
use sync::{RsyncRemote, RsyncSettings, SystemRunner};

fn has_rsync() -> bool {
    std::process::Command::new("rsync")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A fake ssh: skips its options and the host, then runs the command in `home`.
fn fake_ssh(dir: &Path, home: &Path) -> PathBuf {
    let script = dir.join("fake-ssh");
    let text = format!(
        "#!/bin/sh\n\
         while [ $# -gt 0 ]; do\n\
           case \"$1\" in\n\
             -o|-p|-i|-l) shift 2 ;;\n\
             *) break ;;\n\
           esac\n\
         done\n\
         shift\n\
         cd '{}' || exit 1\n\
         exec sh -c \"$*\"\n",
        home.display()
    );
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[test]
fn transfers_through_rsync() {
    if !has_rsync() {
        eprintln!("rsync not installed: skipped");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("nas home");
    fs::create_dir_all(&home).unwrap();
    let mut settings = RsyncSettings::new("nas");
    settings.ssh = fake_ssh(tmp.path(), &home).to_string_lossy().into_owned();
    settings.key = Some("/keys/my key".into());
    let remote = RsyncRemote {
        settings,
        runner: Arc::new(SystemRunner::default()),
    };
    remote.check().unwrap();

    let pc = tmp.path().join("pc saves");
    fs::create_dir_all(pc.join("sub dir")).unwrap();
    fs::write(pc.join("a b.txt"), vec![b'a'; 3000]).unwrap();
    fs::write(pc.join("sub dir/it's.dat"), "x").unwrap();
    let target = Path::new("~/lico/saves/My Game");

    let dry = remote
        .push(&pc, target, TransferOptions { dry_run: true }, &mut |_| {})
        .unwrap();
    assert_eq!((dry.files, dry.bytes), (2, 3001));
    assert!(!home.join("lico/saves/My Game/a b.txt").exists());

    let mut percents = Vec::new();
    let report = remote
        .push(&pc, target, TransferOptions::default(), &mut |p| {
            percents.push(p.percent)
        })
        .unwrap();
    assert_eq!(report.files, 2);
    assert_eq!(percents.last(), Some(&100));
    assert_eq!(
        fs::read_to_string(home.join("lico/saves/My Game/sub dir/it's.dat")).unwrap(),
        "x"
    );
    let again = remote
        .push(&pc, target, TransferOptions::default(), &mut |_| {})
        .unwrap();
    assert_eq!(again.files, 0);

    let mut names: Vec<(String, bool)> = remote
        .list(target)
        .unwrap()
        .into_iter()
        .map(|e| (e.name, e.is_dir))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [("a b.txt".to_owned(), false), ("sub dir".to_owned(), true)]
    );
    assert!(remote.list(Path::new("nothing/here")).unwrap().is_empty());

    remote
        .delete(&[PathBuf::from("lico/saves/My Game/a b.txt")])
        .unwrap();
    let back = tmp.path().join("restored");
    remote
        .pull(target, &back, TransferOptions::default(), &mut |_| {})
        .unwrap();
    assert!(back.join("sub dir/it's.dat").exists());
    assert!(!back.join("a b.txt").exists());
    let none = remote
        .pull(
            Path::new("nothing"),
            &back,
            TransferOptions::default(),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(none.files, 0);
}
