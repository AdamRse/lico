//! `SystemRunner`: starts a game in its own process group and follows it until the last
//! process of that group is gone (launcher scripts and Wine often exit before the game).
//! `GroupControl` signals the whole group: SIGTERM to ask, SIGKILL to force.
//! Must not decide when to stop a game: the supervisor does.

use std::fs::File;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

use lico_core::model::LaunchSpec;
use lico_core::services::{ExitStatus, ProcessControl, ProcessRunner, RunningProcess};
use lico_core::{CoreError, CoreResult};
use rustix::io::Errno;
use rustix::process::{Pid, Signal, WaitOptions};

/// Makes lico adopt the orphaned processes of its games (Linux "child subreaper"), so that
/// `wait` can follow a game whose launcher exited. Call once at startup, before any launch.
pub fn adopt_orphans() -> std::io::Result<()> {
    rustix::process::set_child_subreaper(Some(rustix::process::getpid()))?;
    Ok(())
}

/// Starts processes for real.
#[derive(Debug, Clone, Default)]
pub struct SystemRunner {
    /// File receiving the game's output (overwritten at each launch); `None` = discarded.
    pub output: Option<PathBuf>,
}

impl SystemRunner {
    fn output_stdio(&self) -> (Stdio, Stdio) {
        let file = self.output.as_ref().and_then(|path| {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            File::create(path)
                .inspect_err(|e| tracing::warn!(path = %path.display(), %e, "no game log"))
                .ok()
        });
        match file.and_then(|f| f.try_clone().ok().map(|c| (f, c))) {
            Some((out, err)) => (out.into(), err.into()),
            None => (Stdio::null(), Stdio::null()),
        }
    }
}

impl ProcessRunner for SystemRunner {
    fn spawn(&self, spec: &LaunchSpec) -> CoreResult<Box<dyn RunningProcess>> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args).envs(&spec.env).stdin(Stdio::null());
        if let Some(dir) = &spec.working_dir {
            cmd.current_dir(dir);
        }
        let (out, err) = self.output_stdio();
        cmd.stdout(out).stderr(err);
        // Own process group (pgid = pid): the whole game can be signalled and waited for.
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let child = cmd
            .spawn()
            .map_err(|e| CoreError::backend(format!("cannot start `{}`", spec.program), e))?;
        let pgid = Pid::from_child(&child);
        tracing::info!(
            program = spec.program,
            pid = pgid.as_raw_nonzero().get(),
            "process started"
        );
        Ok(Box::new(SystemProcess {
            child,
            control: Arc::new(GroupControl { pgid }),
        }))
    }
}

/// A game started by `SystemRunner`.
#[derive(Debug)]
pub struct SystemProcess {
    child: Child,
    control: Arc<GroupControl>,
}

impl RunningProcess for SystemProcess {
    fn pid(&self) -> Option<u32> {
        Some(self.child.id())
    }

    fn wait(&mut self) -> CoreResult<ExitStatus> {
        let status = self
            .child
            .wait()
            .map_err(|e| CoreError::backend("cannot wait for the game", e))?;
        // Then wait for the rest of the group (adopted orphans), blocking, until none is left.
        loop {
            match rustix::process::waitpgid(self.control.pgid, WaitOptions::empty()) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(Errno::CHILD) => break,
                Err(e) => {
                    tracing::warn!(%e, "cannot wait for the game's other processes");
                    break;
                }
            }
        }
        Ok(ExitStatus {
            code: status.code(),
        })
    }

    fn control(&self) -> Arc<dyn ProcessControl> {
        self.control.clone()
    }
}

/// Signals a process group.
#[derive(Debug)]
pub struct GroupControl {
    pgid: Pid,
}

impl GroupControl {
    fn signal(&self, signal: Signal) -> CoreResult<()> {
        match rustix::process::kill_process_group(self.pgid, signal) {
            // Already gone: nothing to stop.
            Ok(()) | Err(Errno::SRCH) => Ok(()),
            Err(e) => Err(CoreError::backend("cannot stop the game", e)),
        }
    }
}

impl ProcessControl for GroupControl {
    fn terminate(&self) -> CoreResult<()> {
        self.signal(Signal::TERM)
    }

    fn kill(&self) -> CoreResult<()> {
        self.signal(Signal::KILL)
    }
}
