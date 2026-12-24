//! The backends on a "NAS" of this PC: a fake `ssh` script runs what the NAS would (rsync, or
//! OpenSSH's `sftp-server`) in a temporary home. Skipped when the program is not installed;
//! `LICO_SFTP_SERVER` tells where `sftp-server` is, if not in a usual place.
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::services::{RemoteProblem, RemoteStorage, TransferOptions};
use sync::{FolderRemote, PARTIAL_DIR, RsyncRemote, SftpRemote, SshSettings, SystemRunner};

/// Where `sftp-server` is on Debian, Arch, Fedora and openSUSE.
fn sftp_server() -> Option<PathBuf> {
    std::env::var_os("LICO_SFTP_SERVER")
        .into_iter()
        .map(PathBuf::from)
        .chain(
            [
                "/usr/lib/openssh/sftp-server",
                "/usr/lib/ssh/sftp-server",
                "/usr/libexec/openssh/sftp-server",
                "/usr/libexec/ssh/sftp-server",
            ]
            .map(PathBuf::from),
        )
        .find(|p| p.is_file())
}

/// A fake ssh: skips its options and the host, then runs `command` in `home`.
fn fake_ssh(dir: &Path, home: &Path, command: &str) -> SshSettings {
    let script = dir.join("fake-ssh");
    let text = format!(
        "#!/bin/sh\n\
         while [ $# -gt 0 ]; do\n\
           case \"$1\" in\n\
             -o|-p|-i|-l) shift 2 ;;\n\
             -s) shift ;;\n\
             *) break ;;\n\
           esac\n\
         done\n\
         shift\n\
         cd '{}' || exit 1\n\
         {command}\n",
        home.display()
    );
    // Copied by another process: a test starting a program meanwhile would inherit the file open
    // for writing, and Linux then refuses to run it ("Text file busy").
    let source = dir.join("fake-ssh.txt");
    fs::write(&source, text).unwrap();
    let _ = fs::remove_file(&script);
    let copied = std::process::Command::new("cp")
        .args([&source, &script])
        .status();
    assert!(copied.unwrap().success());
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let mut settings = SshSettings::new("nas");
    settings.ssh = script.to_string_lossy().into_owned();
    settings.key = Some("/keys/my key".into());
    settings
}

struct Nas {
    tmp: tempfile::TempDir,
    home: PathBuf,
}

fn nas() -> Nas {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("nas home");
    fs::create_dir_all(&home).unwrap();
    Nas { tmp, home }
}

fn sftp(nas: &Nas) -> Option<SftpRemote> {
    let Some(server) = sftp_server() else {
        eprintln!("sftp-server not installed: skipped");
        return None;
    };
    let command = format!("exec '{}'", server.display());
    let settings = fake_ssh(nas.tmp.path(), &nas.home, &command);
    Some(SftpRemote::new(settings, Vec::new()))
}

#[test]
fn folder_follows_the_contract() {
    let nas = nas();
    let remote = FolderRemote {
        base: nas.home.clone(),
    };
    common::contract(&remote, Path::new("lico"));
}

#[test]
fn rsync_follows_the_contract_without_a_shell() {
    let installed = std::process::Command::new("rsync")
        .arg("--version")
        .output();
    if !installed.is_ok_and(|o| o.status.success()) {
        eprintln!("rsync not installed: skipped");
        return;
    }
    let nas = nas();
    // Anything but rsync is refused, like a NAS account without a shell.
    let only_rsync = "case \"$*\" in 'rsync --server '*) exec sh -c \"$*\";; *) exit 1;; esac";
    let remote = RsyncRemote {
        settings: fake_ssh(nas.tmp.path(), &nas.home, only_rsync),
        runner: Arc::new(SystemRunner::default()),
        scratch: nas.tmp.path().join("scratch"),
    };
    common::contract(&remote, Path::new("~/my lico/x"));
    common::contract(&remote, &nas.home.join("absolute/lico"));
}

#[test]
fn sftp_follows_the_contract() {
    let nas = nas();
    if let Some(remote) = sftp(&nas) {
        common::contract(&remote, Path::new("~/my lico/x"));
        common::contract(&remote, &nas.home.join("absolute/lico"));
    }
}

#[test]
fn sftp_goes_on_with_an_interrupted_file() {
    let nas = nas();
    let Some(remote) = sftp(&nas) else { return };
    let pc = nas.tmp.path().join("pc");
    fs::create_dir_all(&pc).unwrap();
    let data: Vec<u8> = (0..8_000_000u32).map(|n| (n % 251) as u8).collect();
    fs::write(pc.join("game.7z"), &data).unwrap();
    let options = TransferOptions::default();
    let target = Path::new("lico/games");

    // The name of the unfinished copy is seen while the file is being sent.
    let partial = nas.home.join(target).join(PARTIAL_DIR);
    let mut name = None;
    remote
        .push(&pc, target, options, &mut |_| {
            if name.is_none() {
                let mut found = fs::read_dir(&partial).unwrap().flatten();
                name = found.next().map(|e| e.file_name());
            }
        })
        .unwrap();
    assert!(!partial.exists());

    // Interrupted at 6 MB, next to an unfinished copy nobody wants any more.
    fs::remove_file(nas.home.join("lico/games/game.7z")).unwrap();
    fs::create_dir_all(&partial).unwrap();
    fs::write(partial.join(name.unwrap()), &data[..6_000_000]).unwrap();
    fs::write(partial.join("0123"), "old").unwrap();
    let mut first = None;
    remote
        .push(&pc, target, options, &mut |p| {
            first.get_or_insert(p.bytes);
        })
        .unwrap();
    assert!(first.unwrap() > 3_000_000, "goes on: {first:?}");
    assert_eq!(fs::read(nas.home.join("lico/games/game.7z")).unwrap(), data);
    assert!(!partial.exists());
}

#[test]
fn sftp_explains_failures() {
    let nas = nas();
    let problem = |command: &str| {
        let settings = fake_ssh(nas.tmp.path(), &nas.home, command);
        let remote = SftpRemote::new(settings, Vec::new());
        remote.check(Path::new("lico")).unwrap_err()
    };
    let off = problem("echo 'ssh: connect to host nas port 22: No route to host' >&2; exit 255");
    assert_eq!(off.problem, RemoteProblem::Unreachable);
    assert!(off.detail.contains("No route"), "{off}");
    let login = problem("echo 'lico@nas: Permission denied (password).' >&2; exit 255");
    assert_eq!(login.problem, RemoteProblem::Login);
    let none = problem("echo 'subsystem request failed on channel 0' >&2; exit 255");
    assert_eq!(none.problem, RemoteProblem::NoTool);
    // A banner instead of the protocol.
    problem("echo 'Welcome to the NAS, this is no SFTP'");
}

#[test]
fn sftp_says_when_the_folder_is_not_writable() {
    let nas = nas();
    let Some(remote) = sftp(&nas) else { return };
    let locked = nas.home.join("locked");
    fs::create_dir_all(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(locked.join("root"), "").is_ok() {
        return; // root may write anywhere
    }
    let denied = |path: &str| remote.check(Path::new(path)).unwrap_err().problem;
    assert_eq!(denied("locked"), RemoteProblem::Denied);
    assert_eq!(denied("locked/lico"), RemoteProblem::Denied);
    // The conversation goes on after a refusal.
    remote.check(Path::new("fine")).unwrap();
}
