//! Tests of `RsyncRemote` with a scripted command runner: arguments built, output read,
//! failures explained.

use std::collections::VecDeque;
use std::io;
use std::sync::Mutex;

use super::*;

/// Replays queued outputs and records the commands.
#[derive(Default)]
struct Scripted {
    outputs: Mutex<VecDeque<CommandOutput>>,
    calls: Mutex<Vec<(String, Vec<String>)>>,
}

impl Scripted {
    fn with(outputs: Vec<CommandOutput>) -> Arc<Self> {
        Arc::new(Self {
            outputs: Mutex::new(outputs.into()),
            calls: Mutex::default(),
        })
    }

    fn calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.lock().unwrap().clone()
    }
}

impl CommandRunner for Scripted {
    fn run(
        &self,
        program: &str,
        args: &[String],
        line: &mut dyn FnMut(&str),
    ) -> io::Result<CommandOutput> {
        self.calls
            .lock()
            .unwrap()
            .push((program.to_owned(), args.to_vec()));
        let out = self.outputs.lock().unwrap().pop_front().unwrap_or_default();
        out.stdout.lines().for_each(line);
        Ok(out)
    }
}

fn ok(stdout: &str) -> CommandOutput {
    CommandOutput {
        code: Some(0),
        stdout: stdout.into(),
        stderr: String::new(),
    }
}

fn fail(code: i32, stderr: &str) -> CommandOutput {
    CommandOutput {
        code: Some(code),
        stdout: String::new(),
        stderr: stderr.into(),
    }
}

fn remote(runner: &Arc<Scripted>) -> RsyncRemote {
    let mut settings = RsyncSettings::new("nas");
    settings.port = Some(6032);
    settings.user = Some("adam".into());
    settings.key = Some("/home/me/.ssh/my key".into());
    RsyncRemote {
        settings,
        runner: runner.clone(),
    }
}

#[test]
fn ssh_options_carry_port_user_key_and_time_limits() {
    let runner = Scripted::with(vec![ok("rsync  version 3.2.7  protocol version 31\n")]);
    remote(&runner).check().unwrap();
    let (program, args) = &runner.calls()[0];
    assert_eq!(program, "ssh");
    for expected in [
        "BatchMode=yes",
        "ConnectTimeout=15",
        "ServerAliveInterval=5",
        "6032",
        "/home/me/.ssh/my key",
        "adam",
    ] {
        assert!(args.iter().any(|a| a == expected), "{expected} in {args:?}");
    }
    assert_eq!(&args[args.len() - 2..], ["nas", "rsync --version"]);
}

#[test]
fn a_password_login_asks_once_and_skips_the_usual_keys() {
    let mut settings = RsyncSettings::new("nas");
    settings.password = true;
    let options = settings.ssh_options().join(" ");
    assert!(!options.contains("BatchMode"), "{options}");
    assert!(options.contains("NumberOfPasswordPrompts=1"), "{options}");
    assert!(!options.contains("publickey"), "{options}");
    settings.key = Some("/k".into());
    let options = settings.ssh_options().join(" ");
    assert!(options.contains("=publickey,"), "{options}");
}

#[test]
fn check_explains_failures() {
    let runner = Scripted::with(vec![
        fail(255, "ssh: connect to host nas port 6032: No route to host"),
        fail(255, "adam@nas: Permission denied (publickey)."),
        fail(127, "sh: rsync: command not found"),
    ]);
    let r = remote(&runner);
    let problem = || r.check().unwrap_err().problem;
    assert_eq!(problem(), RemoteProblem::Unreachable);
    assert_eq!(problem(), RemoteProblem::Login);
    assert_eq!(problem(), RemoteProblem::NoTool);
}

#[test]
fn push_creates_the_folder_then_copies_with_progress() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Scripted::with(vec![
        ok(""),
        ok(
            "      512  50%  1.00kB/s  0:00:01 (xfr#1, to-chk=1/2)\n     1024 100%  1.00kB/s  0:00:01 (xfr#2, to-chk=0/2)\n\nNumber of regular files transferred: 2\nTotal transferred file size: 1,024 bytes\n",
        ),
    ]);
    let mut seen = Vec::new();
    let report = remote(&runner)
        .push(
            dir.path(),
            Path::new("~/lico/saves/it's"),
            TransferOptions::default(),
            &mut |p| seen.push(p.percent),
        )
        .unwrap();
    assert_eq!(
        report,
        TransferReport {
            files: 2,
            bytes: 1024
        }
    );
    assert_eq!(seen, [50, 100]);
    let calls = runner.calls();
    assert_eq!(
        calls[0].1.last().unwrap(),
        r"mkdir -p -- 'lico/saves/it'\''s'"
    );
    let (program, args) = &calls[1];
    assert_eq!(program, "rsync");
    let rsh = &args[args.iter().position(|a| a == "-e").unwrap() + 1];
    assert!(
        rsh.starts_with("ssh -o ") && rsh.contains(" -o BatchMode=yes "),
        "{rsh}"
    );
    assert!(rsh.contains("'/home/me/.ssh/my key'"), "{rsh}");
    assert_eq!(args[args.len() - 1], "nas:lico/saves/it's/");
    assert_eq!(args[args.len() - 2], format!("{}/", dir.path().display()));
    assert!(!args.contains(&"--dry-run".to_owned()));
    assert!(!args.iter().any(|a| a == "--delete"));
}

#[test]
fn push_refuses_a_missing_folder_and_dry_runs_change_nothing() {
    let runner = Scripted::with(vec![ok("Number of regular files transferred: 5\n")]);
    let r = remote(&runner);
    let err = r
        .push(
            Path::new("/no/such/folder"),
            Path::new("x"),
            TransferOptions::default(),
            &mut |_| {},
        )
        .unwrap_err();
    assert_eq!(err.problem, RemoteProblem::Local);
    assert!(runner.calls().is_empty());

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("new");
    let report = r
        .pull(
            Path::new("/volume1/roms"),
            &target,
            TransferOptions { dry_run: true },
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(report.files, 5);
    assert!(!target.exists(), "a dry run creates nothing here");
    let args = &runner.calls()[0].1;
    assert!(args.contains(&"--dry-run".to_owned()));
    assert_eq!(args[args.len() - 2], "nas:/volume1/roms/");
}

#[test]
fn missing_remote_folders_are_empty() {
    let missing = "rsync: [sender] change_dir \"/home/adam/lico\" failed: No such file or directory (2)\nrsync error: some files/attrs were not transferred (code 23)";
    let runner = Scripted::with(vec![
        fail(23, missing),
        fail(23, missing),
        ok("drwxr-xr-x 4096 2026/12/22 10:00:00 .\n-rw-r--r-- 10 2026/12/22 10:00:00 a.tar.gz\n"),
    ]);
    let r = remote(&runner);
    assert!(r.list(Path::new("lico")).unwrap().is_empty());
    let dir = tempfile::tempdir().unwrap();
    let report = r
        .pull(
            Path::new("lico"),
            dir.path(),
            TransferOptions::default(),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(report, TransferReport::default());
    let entries = r.list(Path::new("lico")).unwrap();
    assert_eq!(entries[0].name, "a.tar.gz");
}

#[test]
fn delete_quotes_paths_in_batches() {
    let runner = Scripted::with(vec![ok(""), ok("")]);
    let files: Vec<PathBuf> = (0..150)
        .map(|i| PathBuf::from(format!("s/{i} a")))
        .collect();
    remote(&runner).delete(&files).unwrap();
    let calls = runner.calls();
    assert_eq!(calls.len(), 2);
    let command = calls[0].1.last().unwrap();
    assert!(command.starts_with("rm -f -- 's/0 a' 's/1 a'"), "{command}");
    remote(&Scripted::with(Vec::new())).delete(&[]).unwrap();
}

#[test]
fn ipv6_hosts_are_bracketed() {
    let s = RsyncSettings::new("fe80::1");
    assert_eq!(s.remote_spec(Path::new("~")), "[fe80::1]:./");
}
