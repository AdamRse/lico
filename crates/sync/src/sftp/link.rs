//! `Link`: the ssh process an SFTP conversation goes through (`ssh -s <host> sftp`). Keeps its
//! error output, which tells why a connection failed. Must not know the protocol.

use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;

/// Both ends of the conversation: to the NAS, from the NAS.
pub type Streams = (Box<dyn Write + Send>, Box<dyn Read + Send>);

/// A running ssh; stopped when dropped.
pub struct Link {
    child: Child,
    errors: Option<JoinHandle<String>>,
}

impl Link {
    /// Starts `program` with `args`, and `env` added to its environment.
    pub fn open(
        program: &str,
        args: &[String],
        env: &[(String, String)],
    ) -> io::Result<(Self, Streams)> {
        let mut child = Command::new(program)
            .args(args)
            .envs(env.iter().map(|(name, value)| (name, value)))
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        // Read on its own thread, so ssh never blocks on a full pipe.
        let errors = child.stderr.take().map(|mut err| {
            std::thread::spawn(move || {
                let mut text = Vec::new();
                let _ = err.read_to_end(&mut text);
                String::from_utf8_lossy(&text).into_owned()
            })
        });
        let (input, output) = (child.stdin.take(), child.stdout.take());
        let link = Self { child, errors };
        match (input, output) {
            (Some(input), Some(output)) => Ok((link, (Box::new(input), Box::new(output)))),
            _ => Err(io::Error::other("no pipe to ssh")),
        }
    }

    /// Exit code and error output of an ssh whose conversation ended (its streams are closed).
    pub fn ended(mut self) -> (Option<i32>, String) {
        let code = self.child.wait().ok().and_then(|status| status.code());
        let errors = self.errors.take().and_then(|thread| thread.join().ok());
        (code, errors.unwrap_or_default())
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // Every request was answered: nothing is lost, and a dead network cannot hold us.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
