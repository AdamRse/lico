//! The real `lico` program as `SSH_ASKPASS`: answers ssh's password question, and only that.
//! Password login on a real server, run by hand (ignored by default):
//! `LICO_NAS_HOST=… LICO_NAS_PORT=… LICO_NAS_USER=… LICO_NAS_PASSWORD=… cargo test -p app --test askpass -- --ignored`
//! Writes only in `lico-test-password` in that user's home; delete it afterwards.

use std::path::Path;
use std::process::{Command, Output};
use std::sync::Arc;

use lico_core::services::{RemoteProblem, RemoteStorage, TransferOptions};
use storage::Secrets;
use storage::secrets::NAS_PASSWORD;
use sync::{RsyncRemote, RsyncSettings, SystemRunner};

const LICO: &str = env!("CARGO_BIN_EXE_lico");
const SECRETS_DIR: &str = "LICO_ASKPASS_SECRETS";

fn ask(secrets: &Secrets, question: &str) -> std::io::Result<Output> {
    Command::new(LICO)
        .arg(question)
        .env(SECRETS_DIR, secrets.dir())
        .output()
}

#[test]
fn answers_the_password_question_only() {
    let tmp = tempfile::tempdir().unwrap();
    let secrets = Secrets::new(tmp.path());
    assert!(
        !ask(&secrets, "lico@nas's password: ")
            .unwrap()
            .status
            .success()
    );
    secrets.set(NAS_PASSWORD, "p@ss w0rd'\"é").unwrap();
    let out = ask(&secrets, "(lico@nas) Password: ").unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "p@ss w0rd'\"é\n");
    let out = ask(&secrets, "Enter passphrase for key '/k': ").unwrap();
    assert!(!out.status.success() && out.stdout.is_empty());
}

#[test]
#[ignore = "needs a real SSH server: set LICO_NAS_HOST, LICO_NAS_PASSWORD…"]
fn password_login_on_a_real_nas() {
    let var = |name: &str| std::env::var(name).ok();
    let tmp = tempfile::tempdir().unwrap();
    let secrets = Secrets::new(tmp.path().join("secrets"));
    let mut settings = RsyncSettings::new(var("LICO_NAS_HOST").expect("set LICO_NAS_HOST"));
    settings.port = var("LICO_NAS_PORT").map(|p| p.parse().unwrap());
    settings.user = var("LICO_NAS_USER");
    settings.password = true;
    let env = [
        ("SSH_ASKPASS", LICO),
        ("SSH_ASKPASS_REQUIRE", "force"),
        (SECRETS_DIR, secrets.dir().to_str().unwrap()),
    ];
    let remote = RsyncRemote {
        settings,
        runner: Arc::new(SystemRunner {
            env: env.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
        }),
    };

    secrets.set(NAS_PASSWORD, "wrong").unwrap();
    assert_eq!(remote.check().unwrap_err().problem, RemoteProblem::Login);

    let password = var("LICO_NAS_PASSWORD").expect("set LICO_NAS_PASSWORD");
    secrets.set(NAS_PASSWORD, &password).unwrap();
    remote.check().unwrap();
    let pc = tmp.path().join("pc");
    std::fs::create_dir_all(&pc).unwrap();
    std::fs::write(pc.join("save.bin"), "hello").unwrap();
    let target = Path::new("lico-test-password");
    let options = TransferOptions::default();
    remote.push(&pc, target, options, &mut |_| {}).unwrap();
    assert_eq!(remote.list(target).unwrap().len(), 1);
    let back = tmp.path().join("back");
    remote.pull(target, &back, options, &mut |_| {}).unwrap();
    assert_eq!(
        std::fs::read_to_string(back.join("save.bin")).unwrap(),
        "hello"
    );
    remote.delete(&[target.join("save.bin")]).unwrap();
}
