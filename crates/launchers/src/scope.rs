//! Game scopes: each game runs in its own systemd user scope (a cgroup v2), so every process it
//! starts is followed and stopped together, even Wine processes that leave the process group
//! (`setsid`). `Scopes` wraps a command in `systemd-run --user --scope`; `ScopeWatch` finds the
//! scope's cgroup, blocks until it is empty (inotify on `cgroup.events`, no polling) and
//! signals its processes. Must not decide when to stop a game: the supervisor does.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lico_core::model::LaunchSpec;
use lico_core::{CoreError, CoreResult};
use rustix::fs::inotify;
use rustix::io::Errno;
use rustix::process::{Pid, Signal};

/// Mount point of the unified (v2) cgroup hierarchy.
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// How long `systemd-run` gets to move the game into its scope before lico gives up on it.
const SCOPE_START_TIMEOUT: Duration = Duration::from_secs(5);

/// Delay between two looks at the starting game's cgroup (only while `systemd-run` sets up).
const SCOPE_START_POLL: Duration = Duration::from_millis(10);

/// Unique suffix of the scope names of this lico process.
static NEXT_SCOPE: AtomicU64 = AtomicU64::new(1);

/// Starts games in systemd user scopes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scopes {
    /// The `systemd-run` program.
    pub systemd_run: PathBuf,
    /// Root of the cgroup v2 hierarchy (`/sys/fs/cgroup`).
    pub cgroup_root: PathBuf,
}

impl Scopes {
    /// Scopes if usable here: `systemd-run` in `path_var`, cgroup v2 mounted and a user
    /// session bus in `runtime_dir` (`$XDG_RUNTIME_DIR`). `None` = use process groups only.
    pub fn detect(path_var: Option<&std::ffi::OsStr>, runtime_dir: Option<&Path>) -> Option<Self> {
        let systemd_run = path_var.and_then(|p| crate::runners::find_in_path(p, "systemd-run"))?;
        let cgroup_root = PathBuf::from(CGROUP_ROOT);
        let cgroup2 = cgroup_root.join("cgroup.controllers").is_file();
        let bus = runtime_dir.is_some_and(|d| d.join("bus").exists());
        (cgroup2 && bus).then_some(Self {
            systemd_run,
            cgroup_root,
        })
    }

    /// A new unique scope unit name (without the `.scope` suffix).
    pub fn new_unit() -> String {
        let n = NEXT_SCOPE.fetch_add(1, Ordering::Relaxed);
        format!("lico-game-{}-{n}", std::process::id())
    }

    /// `spec` run inside the scope `unit`: `systemd-run` sets up the scope then *becomes* the
    /// program (same pid, environment and working dir). Pure.
    pub fn wrap(&self, spec: &LaunchSpec, unit: &str) -> LaunchSpec {
        let mut wrapped = LaunchSpec::new(self.systemd_run.to_string_lossy());
        wrapped.args = [
            "--user",
            "--scope",
            "--collect",
            "--quiet",
            &format!("--unit={unit}"),
            "--",
            &spec.program,
        ]
        .into_iter()
        .map(String::from)
        .chain(spec.args.iter().cloned())
        .collect();
        wrapped.env = spec.env.clone();
        wrapped.working_dir = spec.working_dir.clone();
        wrapped
    }
}

/// The cgroup of one started game.
#[derive(Debug)]
pub struct ScopeWatch {
    dir: PathBuf,
}

impl ScopeWatch {
    /// Waits until the process `pid` (started through `Scopes::wrap`) is inside its scope
    /// `unit`, then returns the scope's cgroup. `None` if it never got there (exited first,
    /// or `systemd-run` failed): the caller falls back to the process group.
    pub fn find(scopes: &Scopes, pid: u32, unit: &str) -> Option<Self> {
        let suffix = format!("/{unit}.scope");
        let deadline = Instant::now() + SCOPE_START_TIMEOUT;
        loop {
            let text = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
            if let Some(path) = parse_proc_cgroup(&text).filter(|p| p.ends_with(&suffix)) {
                let dir = scopes.cgroup_root.join(path.trim_start_matches('/'));
                return Some(Self { dir });
            }
            if Instant::now() >= deadline {
                tracing::warn!(unit, "the game did not enter its scope");
                return None;
            }
            std::thread::sleep(SCOPE_START_POLL);
        }
    }

    /// A watch on an existing cgroup folder (tests).
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The scope's cgroup folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Blocks until no process is left in the scope (or the scope is gone).
    pub fn wait_empty(&self) -> CoreResult<()> {
        let events = self.dir.join("cgroup.events");
        let fail = |e: Errno| CoreError::backend("cannot follow the game's processes", e);
        let fd = inotify::init(inotify::CreateFlags::CLOEXEC).map_err(fail)?;
        match inotify::add_watch(&fd, &events, inotify::WatchFlags::MODIFY) {
            Ok(_) => {}
            // Scope already removed: the game is over.
            Err(Errno::NOENT) => return Ok(()),
            Err(e) => return Err(fail(e)),
        }
        let mut buf = [0u8; 1024];
        // Checked after the watch is set, so no change can be missed in between.
        while populated(&events) {
            match rustix::io::read(&fd, &mut buf) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(e) => return Err(fail(e)),
            }
        }
        Ok(())
    }

    /// Sends `signal` to every process of the scope; SIGKILL uses `cgroup.kill` when the
    /// kernel has it (atomic, also catches processes forking meanwhile).
    pub fn signal(&self, signal: Signal) -> CoreResult<()> {
        if signal == Signal::KILL && std::fs::write(self.dir.join("cgroup.kill"), "1").is_ok() {
            return Ok(());
        }
        let procs = match std::fs::read_to_string(self.dir.join("cgroup.procs")) {
            Ok(text) => text,
            // Scope gone: nothing left to stop.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(CoreError::backend("cannot list the game's processes", e)),
        };
        for pid in procs.lines().filter_map(|l| l.trim().parse::<i32>().ok()) {
            if let Some(pid) = Pid::from_raw(pid) {
                match rustix::process::kill_process(pid, signal) {
                    Ok(()) | Err(Errno::SRCH) => {}
                    Err(e) => tracing::warn!(%e, pid = pid.as_raw_nonzero().get(), "cannot signal"),
                }
            }
        }
        Ok(())
    }
}

/// Whether `cgroup.events` says processes are left; a missing file means the scope is gone.
fn populated(events: &Path) -> bool {
    std::fs::read_to_string(events).is_ok_and(|text| events_populated(&text))
}

/// The `populated` value of a `cgroup.events` text. Pure.
fn events_populated(text: &str) -> bool {
    text.lines()
        .filter_map(|l| l.split_once(' '))
        .any(|(key, value)| key == "populated" && value.trim() == "1")
}

/// The cgroup v2 path in a `/proc/<pid>/cgroup` text (`0::/user.slice/...`). Pure.
fn parse_proc_cgroup(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|l| l.strip_prefix("0::"))
        .map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_the_command_in_a_user_scope() {
        let scopes = Scopes {
            systemd_run: "/usr/bin/systemd-run".into(),
            cgroup_root: CGROUP_ROOT.into(),
        };
        let mut spec = LaunchSpec::new("/games/a b/run").arg("--x").arg("y z");
        spec.env.insert("K".into(), "V".into());
        spec.working_dir = Some("/games".into());
        let wrapped = scopes.wrap(&spec, "lico-game-1-1");
        assert_eq!(wrapped.program, "/usr/bin/systemd-run");
        assert_eq!(
            wrapped.args,
            [
                "--user",
                "--scope",
                "--collect",
                "--quiet",
                "--unit=lico-game-1-1",
                "--",
                "/games/a b/run",
                "--x",
                "y z"
            ]
        );
        assert_eq!(wrapped.env, spec.env);
        assert_eq!(wrapped.working_dir, spec.working_dir);
    }

    #[test]
    fn unit_names_are_unique() {
        assert_ne!(Scopes::new_unit(), Scopes::new_unit());
    }

    #[test]
    fn parses_cgroup_files() {
        assert_eq!(
            parse_proc_cgroup("0::/user.slice/app.slice/lico-game-1-1.scope\n"),
            Some("/user.slice/app.slice/lico-game-1-1.scope")
        );
        assert_eq!(parse_proc_cgroup("1:name=systemd:/x\n"), None);
        assert!(events_populated("populated 1\nfrozen 0\n"));
        assert!(!events_populated("populated 0\nfrozen 0\n"));
        assert!(!events_populated(""));
    }

    #[test]
    fn a_missing_scope_is_empty_and_needs_no_signal() {
        let tmp = tempfile::tempdir().unwrap();
        let watch = ScopeWatch::at(tmp.path().join("gone.scope"));
        watch.wait_empty().unwrap();
        watch.signal(Signal::TERM).unwrap();
    }

    #[test]
    fn waits_until_the_events_file_says_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let events = tmp.path().join("cgroup.events");
        std::fs::write(&events, "populated 1\n").unwrap();
        let watch = ScopeWatch::at(tmp.path().to_path_buf());
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            std::fs::write(&events, "populated 0\n").unwrap();
        });
        let start = Instant::now();
        watch.wait_empty().unwrap();
        assert!(start.elapsed() >= Duration::from_millis(90));
        writer.join().unwrap();
    }
}
