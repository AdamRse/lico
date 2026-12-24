//! The backends on a real NAS, run by hand (ignored by default):
//! `LICO_NAS_HOST=<ssh host or alias> [LICO_NAS_PORT=22] [LICO_NAS_KEY=<file>] [LICO_NAS_DIR=lico-test]
//! cargo test -p sync --test real_nas -- --ignored --nocapture`
//! Writes only inside `LICO_NAS_DIR` (delete it afterwards).

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers outside #[test] functions

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use lico_core::services::RemoteStorage;
use sync::{RsyncRemote, SftpRemote, SshSettings, SystemRunner};

fn settings() -> SshSettings {
    let var = |name: &str| std::env::var(name).ok();
    let mut settings = SshSettings::new(var("LICO_NAS_HOST").expect("set LICO_NAS_HOST"));
    settings.port = var("LICO_NAS_PORT").map(|p| p.parse().unwrap());
    settings.key = var("LICO_NAS_KEY").map(PathBuf::from);
    settings
}

fn run(remote: &dyn RemoteStorage) {
    let dir = std::env::var("LICO_NAS_DIR").unwrap_or_else(|_| "lico-test".into());
    let started = Instant::now();
    common::contract(remote, &Path::new(&dir).join(remote.name()));
    println!("{}: {:?}", remote.name(), started.elapsed());
}

#[test]
#[ignore = "needs a real NAS: set LICO_NAS_HOST"]
fn sftp_on_a_real_nas() {
    run(&SftpRemote::new(settings(), Vec::new()));
}

#[test]
#[ignore = "needs a real NAS: set LICO_NAS_HOST"]
fn rsync_on_a_real_nas() {
    let scratch = tempfile::tempdir().unwrap();
    run(&RsyncRemote {
        settings: settings(),
        runner: Arc::new(SystemRunner::default()),
        scratch: scratch.path().into(),
    });
}
