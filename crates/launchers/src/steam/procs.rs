//! `ProcessTable`: what the Steam launcher needs to know about processes it did not start.
//! Steam runs each game under `reaper SteamLaunch AppId=<id> -- ...` and keeps that reaper
//! alive until every process of the game is gone, so the reaper is the game.
//! `ProcFs` is the real table (`/proc` + pidfd); tests use a fake.

use std::collections::BTreeMap;
use std::path::Path;

use lico_core::{CoreError, CoreResult};
use rustix::event::{PollFd, PollFlags};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal};

/// Running processes, seen from the Steam launcher.
pub trait ProcessTable: Send + Sync {
    /// Pid of the process running Steam app `appid` (its `reaper`), if any.
    fn find_app(&self, appid: &str) -> Option<u32>;
    /// Blocks until `pid` has exited (no polling: waits on a pidfd).
    fn wait_exit(&self, pid: u32) -> CoreResult<()>;
    /// Sends SIGTERM (or SIGKILL when `kill`) to `pid` and all its descendants.
    fn signal_tree(&self, pid: u32, kill: bool) -> CoreResult<()>;
}

/// Whether a command line (arguments) is Steam's launch of the game `appid`. Steam first runs
/// the game's install scripts under a short-lived `reaper ... Install=1`: that one is not the game.
pub fn is_steam_launch(args: &[&str], appid: &str) -> bool {
    let wanted = format!("AppId={appid}");
    // Only the part before `--` belongs to the reaper; the game's own args come after.
    let own = args.split(|a| *a == "--").next().unwrap_or_default();
    own.contains(&"SteamLaunch")
        && own.contains(&wanted.as_str())
        && !own.iter().any(|a| a.starts_with("Install="))
}

/// `root` and all its descendants, parents before children, from a `pid → parent` map.
pub fn tree(parents: &BTreeMap<u32, u32>, root: u32) -> Vec<u32> {
    let mut out = vec![root];
    let mut i = 0;
    while let Some(&pid) = out.get(i) {
        let children: Vec<u32> = parents
            .iter()
            .filter(|&(child, &parent)| parent == pid && !out.contains(child))
            .map(|(&child, _)| child)
            .collect();
        out.extend(children);
        i += 1;
    }
    out
}

/// The real process table of this PC.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcFs;

impl ProcFs {
    fn pids() -> impl Iterator<Item = u32> {
        std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
    }

    /// Parent pid from `/proc/<pid>/stat` (field after the `(command)`, which may hold spaces).
    fn parent(pid: u32) -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after = &stat[stat.rfind(')')? + 1..];
        after.split_whitespace().nth(1)?.parse().ok()
    }
}

impl ProcessTable for ProcFs {
    fn find_app(&self, appid: &str) -> Option<u32> {
        Self::pids().find(|pid| {
            let Ok(raw) = std::fs::read(Path::new("/proc").join(pid.to_string()).join("cmdline"))
            else {
                return false;
            };
            let text = String::from_utf8_lossy(&raw);
            let args: Vec<&str> = text.split('\0').filter(|a| !a.is_empty()).collect();
            is_steam_launch(&args, appid)
        })
    }

    fn wait_exit(&self, pid: u32) -> CoreResult<()> {
        let Some(pid) = Pid::from_raw(i32::try_from(pid).unwrap_or(0)) else {
            return Ok(());
        };
        let fd = match rustix::process::pidfd_open(pid, PidfdFlags::empty()) {
            Ok(fd) => fd,
            // Already gone.
            Err(Errno::SRCH) => return Ok(()),
            Err(e) => return Err(CoreError::backend("cannot watch the Steam game", e)),
        };
        loop {
            let mut fds = [PollFd::new(&fd, PollFlags::IN)];
            match rustix::event::poll(&mut fds, None) {
                Ok(_) => return Ok(()),
                Err(Errno::INTR) => {}
                Err(e) => return Err(CoreError::backend("cannot watch the Steam game", e)),
            }
        }
    }

    fn signal_tree(&self, pid: u32, kill: bool) -> CoreResult<()> {
        let parents: BTreeMap<u32, u32> = Self::pids()
            .filter_map(|p| Some((p, Self::parent(p)?)))
            .collect();
        let signal = if kill { Signal::KILL } else { Signal::TERM };
        // Children first, so the reaper does not see them die before it is told to stop.
        for p in tree(&parents, pid).into_iter().rev() {
            let Some(target) = Pid::from_raw(i32::try_from(p).unwrap_or(0)) else {
                continue;
            };
            match rustix::process::kill_process(target, signal) {
                Ok(()) | Err(Errno::SRCH) => {}
                Err(e) => return Err(CoreError::backend("cannot stop the Steam game", e)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_steam_reaper_of_the_app() {
        let reaper = [
            "/home/u/.steam/steam/ubuntu12_32/reaper",
            "SteamLaunch",
            "AppId=620",
            "--",
            "/steam-launch-wrapper",
            "--",
            "./portal2.sh",
        ];
        assert!(is_steam_launch(&reaper, "620"));
        assert!(!is_steam_launch(&reaper, "62"));
        let install = ["reaper", "SteamLaunch", "AppId=620", "Install=1", "--", "x"];
        assert!(!is_steam_launch(&install, "620"));
        assert!(!is_steam_launch(
            &["game", "--", "SteamLaunch", "AppId=620"],
            "620"
        ));
        assert!(!is_steam_launch(&["steam", "AppId=620"], "620"));
    }

    #[test]
    fn tree_lists_descendants_only() {
        let parents = BTreeMap::from([(10, 1), (11, 10), (12, 11), (13, 10), (20, 1)]);
        assert_eq!(tree(&parents, 10), vec![10, 11, 13, 12]);
        assert_eq!(tree(&parents, 99), vec![99]);
    }

    #[test]
    fn real_table_waits_and_signals() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        assert_eq!(ProcFs.find_app("424242"), None);
        ProcFs.signal_tree(pid, false).unwrap();
        // Reap it ourselves (it is our child), then the pidfd wait returns at once.
        child.wait().unwrap();
        ProcFs.wait_exit(pid).unwrap();
    }
}
