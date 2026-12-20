//! Mocks of system-level services: clock, process runner, remote storage, session backend.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use super::lock;
use crate::error::{CoreError, CoreResult};
use crate::model::{LaunchSpec, Mode};
use crate::services::{
    Clock, ExitStatus, ProcessRunner, RemoteStorage, RunningProcess, SessionBackend, TransferReport,
};

/// Clock returning a settable time (starts at the Unix epoch).
#[derive(Debug, Default)]
pub struct FixedClock {
    now: Mutex<Duration>,
}

impl FixedClock {
    /// Clock at `secs` seconds after the epoch.
    pub fn at(secs: u64) -> Self {
        Self {
            now: Mutex::new(Duration::from_secs(secs)),
        }
    }

    /// Moves the time forward.
    pub fn advance(&self, by: Duration) {
        *lock(&self.now) += by;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + *lock(&self.now)
    }
}

/// Process handle returned by `RecordingRunner`: ends immediately with the configured code.
#[derive(Debug)]
pub struct FakeProcess {
    pid: u32,
    code: Option<i32>,
    killed: bool,
}

impl RunningProcess for FakeProcess {
    fn pid(&self) -> Option<u32> {
        Some(self.pid)
    }

    fn wait(&mut self) -> CoreResult<ExitStatus> {
        let code = if self.killed { None } else { self.code };
        Ok(ExitStatus { code })
    }

    fn kill(&mut self) -> CoreResult<()> {
        self.killed = true;
        Ok(())
    }
}

/// Records every spawned `LaunchSpec`; processes exit with `exit_code`. Fails if `fail` is set.
#[derive(Debug, Default)]
pub struct RecordingRunner {
    pub exit_code: i32,
    pub fail: bool,
    spawned: Mutex<Vec<LaunchSpec>>,
    next_pid: AtomicU32,
}

impl RecordingRunner {
    /// Runner whose processes exit with `code`.
    pub fn exiting(code: i32) -> Self {
        Self {
            exit_code: code,
            ..Self::default()
        }
    }

    /// Specs spawned so far, in order.
    pub fn spawned(&self) -> Vec<LaunchSpec> {
        lock(&self.spawned).clone()
    }
}

impl ProcessRunner for RecordingRunner {
    fn spawn(&self, spec: &LaunchSpec) -> CoreResult<Box<dyn RunningProcess>> {
        if self.fail {
            return Err(CoreError::backend("spawn failed", "mock failure"));
        }
        lock(&self.spawned).push(spec.clone());
        Ok(Box::new(FakeProcess {
            pid: 1000 + self.next_pid.fetch_add(1, Ordering::Relaxed),
            code: Some(self.exit_code),
            killed: false,
        }))
    }
}

/// One recorded transfer of `MemoryRemote`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transfer {
    Push { local: PathBuf, remote: PathBuf },
    Pull { remote: PathBuf, local: PathBuf },
}

/// Remote storage recording transfers; every transfer reports one file of `bytes` bytes.
#[derive(Debug, Default)]
pub struct MemoryRemote {
    pub reachable: bool,
    pub bytes: u64,
    transfers: Mutex<Vec<Transfer>>,
}

impl MemoryRemote {
    /// Reachable remote reporting `bytes` per transfer.
    pub fn online(bytes: u64) -> Self {
        Self {
            reachable: true,
            bytes,
            ..Self::default()
        }
    }

    /// Transfers done so far, in order.
    pub fn transfers(&self) -> Vec<Transfer> {
        lock(&self.transfers).clone()
    }

    fn record(&self, t: Transfer) -> CoreResult<TransferReport> {
        if !self.reachable {
            return Err(CoreError::backend("remote unreachable", "mock offline"));
        }
        lock(&self.transfers).push(t);
        Ok(TransferReport {
            files: 1,
            bytes: self.bytes,
        })
    }
}

impl RemoteStorage for MemoryRemote {
    fn name(&self) -> &str {
        "memory"
    }

    fn is_reachable(&self) -> bool {
        self.reachable
    }

    fn push(&self, local: &Path, remote: &Path) -> CoreResult<TransferReport> {
        self.record(Transfer::Push {
            local: local.to_owned(),
            remote: remote.to_owned(),
        })
    }

    fn pull(&self, remote: &Path, local: &Path) -> CoreResult<TransferReport> {
        self.record(Transfer::Pull {
            remote: remote.to_owned(),
            local: local.to_owned(),
        })
    }
}

/// Session backend keeping the mode in memory and recording switches.
#[derive(Debug)]
pub struct FakeSession {
    pub available: bool,
    mode: Mutex<Mode>,
    switches: Mutex<Vec<Mode>>,
}

impl FakeSession {
    /// Available backend currently in `mode`.
    pub fn new(mode: Mode) -> Self {
        Self {
            available: true,
            mode: Mutex::new(mode),
            switches: Mutex::new(Vec::new()),
        }
    }

    /// Modes switched to so far, in order.
    pub fn switches(&self) -> Vec<Mode> {
        lock(&self.switches).clone()
    }
}

impl SessionBackend for FakeSession {
    fn name(&self) -> &str {
        "fake"
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn current_mode(&self) -> CoreResult<Mode> {
        Ok(*lock(&self.mode))
    }

    fn switch_to(&self, mode: Mode) -> CoreResult<()> {
        *lock(&self.mode) = mode;
        lock(&self.switches).push(mode);
        Ok(())
    }
}
