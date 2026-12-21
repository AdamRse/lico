//! Mocks of system-level services: clock, process runner, remote storage, session backend.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use super::lock;
use crate::error::{CoreError, CoreResult};
use crate::model::{LaunchSpec, Mode};
use crate::services::{
    Clock, ExitStatus, ProcessControl, ProcessRunner, RemoteStorage, RunningProcess,
    SessionBackend, TransferReport,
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

/// Shared state of a fake process: its exit (once known) and the stop requests received.
#[derive(Debug, Default)]
struct FakeState {
    /// `Some(code)` once ended (`Some(None)` = killed by a signal).
    exit: Option<Option<i32>>,
    terminated: bool,
    killed: bool,
}

/// Control side of a fake process (also used by tests to end it).
#[derive(Debug, Default)]
pub struct FakeControl {
    state: Mutex<FakeState>,
    ended: Condvar,
    /// When true, `terminate` is ignored (a stuck game): only `kill` ends it.
    ignore_terminate: bool,
}

impl FakeControl {
    /// Ends the process with `code` (the game quit by itself).
    pub fn finish(&self, code: i32) {
        self.end(Some(code));
    }

    /// Whether `terminate` was called.
    pub fn terminated(&self) -> bool {
        lock(&self.state).terminated
    }

    /// Whether `kill` was called.
    pub fn killed(&self) -> bool {
        lock(&self.state).killed
    }

    fn end(&self, code: Option<i32>) {
        let mut state = lock(&self.state);
        state.exit.get_or_insert(code);
        self.ended.notify_all();
    }
}

impl ProcessControl for FakeControl {
    fn terminate(&self) -> CoreResult<()> {
        lock(&self.state).terminated = true;
        if !self.ignore_terminate {
            self.end(None);
        }
        Ok(())
    }

    fn kill(&self) -> CoreResult<()> {
        let mut state = lock(&self.state);
        state.killed = true;
        // A kill always wins, even over an earlier exit code.
        state.exit = Some(None);
        self.ended.notify_all();
        Ok(())
    }
}

/// Process handle returned by `RecordingRunner`.
#[derive(Debug)]
pub struct FakeProcess {
    pid: u32,
    control: Arc<FakeControl>,
}

impl RunningProcess for FakeProcess {
    fn pid(&self) -> Option<u32> {
        Some(self.pid)
    }

    fn wait(&mut self) -> CoreResult<ExitStatus> {
        let mut state = lock(&self.control.state);
        loop {
            if let Some(code) = state.exit {
                return Ok(ExitStatus { code });
            }
            state = self
                .control
                .ended
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn control(&self) -> Arc<dyn ProcessControl> {
        self.control.clone()
    }
}

/// Records every spawned `LaunchSpec`. Processes exit at once with `exit_code`, or with
/// `blocking` keep running until a test calls `FakeControl::finish` or they are stopped.
/// Fails if `fail` is set.
#[derive(Debug, Default)]
pub struct RecordingRunner {
    pub exit_code: i32,
    pub fail: bool,
    pub blocking: bool,
    /// Blocking processes ignore `terminate` (only `kill` stops them).
    pub ignore_terminate: bool,
    spawned: Mutex<Vec<LaunchSpec>>,
    controls: Mutex<Vec<Arc<FakeControl>>>,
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

    /// Runner whose processes run until finished or stopped.
    pub fn blocking() -> Self {
        Self {
            blocking: true,
            ..Self::default()
        }
    }

    /// Specs spawned so far, in order.
    pub fn spawned(&self) -> Vec<LaunchSpec> {
        lock(&self.spawned).clone()
    }

    /// Control of the `index`-th spawned process.
    pub fn control(&self, index: usize) -> Option<Arc<FakeControl>> {
        lock(&self.controls).get(index).cloned()
    }
}

impl ProcessRunner for RecordingRunner {
    fn spawn(&self, spec: &LaunchSpec) -> CoreResult<Box<dyn RunningProcess>> {
        if self.fail {
            return Err(CoreError::backend("spawn failed", "mock failure"));
        }
        lock(&self.spawned).push(spec.clone());
        let control = Arc::new(FakeControl {
            ignore_terminate: self.ignore_terminate,
            ..FakeControl::default()
        });
        if !self.blocking {
            control.finish(self.exit_code);
        }
        lock(&self.controls).push(control.clone());
        Ok(Box::new(FakeProcess {
            pid: 1000 + self.next_pid.fetch_add(1, Ordering::Relaxed),
            control,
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
