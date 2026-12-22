//! `Guard`: a second, sleeping lico (`--restore-setup --wait-parent`) that puts the desktop's
//! screens and sound back when this process ends, however it ends: it waits for the end of a
//! pipe only this process holds, so a crash or a kill wakes it too. Without it a crash would
//! leave the user with only the TV on.

use std::io::Read;
use std::process::{Child, Command, Stdio};

/// Name shown by `ps`: `pkill -x lico` (emergency help of the README) must not kill the guard.
const PROCESS_NAME: &str = "lico-guard";

/// A waiting guard process.
#[derive(Debug)]
pub struct Guard(Child);

impl Guard {
    /// Starts `program` as the guard.
    pub fn start(program: &str) -> std::io::Result<Self> {
        use std::os::unix::process::CommandExt;
        Command::new(program)
            .args(["--restore-setup", "--wait-parent"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            // Own group: Ctrl+C in a terminal ends lico, not its guard.
            .process_group(0)
            .spawn()
            .map(Self)
    }

    /// Has the guard restore now and waits for it; `false` if it failed.
    pub fn finish(mut self) -> bool {
        drop(self.0.stdin.take());
        self.0.wait().is_ok_and(|status| status.success())
    }
}

/// Guard side: sleeps until the parent process is gone.
pub fn wait_parent() {
    let _ = std::fs::write("/proc/self/comm", PROCESS_NAME);
    let mut sink = Vec::new();
    // Nothing is ever written: this returns when the other end closes.
    let _ = std::io::stdin().read_to_end(&mut sink);
}
