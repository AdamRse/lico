//! `CommandRunner`: runs an external tool (rsync, ssh) and streams its output lines, so the
//! rsync backend is unit-tested with a scripted runner. `SystemRunner` runs real processes in
//! the C locale and UTC (stable messages and dates to parse). Must not know about rsync's arguments.

use std::io::{self, Read};
use std::process::{Command, Stdio};

/// What a finished command gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutput {
    /// Exit code; `None` if killed by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    /// Whether the command exited with code 0.
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// Runs external commands.
pub trait CommandRunner: Send + Sync {
    /// Runs `program` with `args` until it ends, calling `line` with each piece of standard
    /// output ended by a newline or a carriage return (rsync's progress lines).
    fn run(
        &self,
        program: &str,
        args: &[String],
        line: &mut dyn FnMut(&str),
    ) -> io::Result<CommandOutput>;
}

/// Runs real processes.
#[derive(Debug, Default, Clone)]
pub struct SystemRunner {
    /// Environment variables added for the tool and the programs it starts.
    pub env: Vec<(String, String)>,
}

impl CommandRunner for SystemRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        line: &mut dyn FnMut(&str),
    ) -> io::Result<CommandOutput> {
        let mut child = Command::new(program)
            .args(args)
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        // stderr is read on its own thread so a chatty tool cannot block on a full pipe.
        let stderr = child.stderr.take().map(|mut err| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = err.read_to_string(&mut text);
                text
            })
        });
        let mut stdout = String::new();
        if let Some(mut out) = child.stdout.take() {
            let mut pending = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = out.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                for &byte in &buf[..n] {
                    if byte == b'\n' || byte == b'\r' {
                        let text = String::from_utf8_lossy(&pending);
                        line(&text);
                        stdout.push_str(&text);
                        stdout.push('\n');
                        pending.clear();
                    } else {
                        pending.push(byte);
                    }
                }
            }
            if !pending.is_empty() {
                let text = String::from_utf8_lossy(&pending);
                line(&text);
                stdout.push_str(&text);
            }
        }
        let status = child.wait()?;
        let stderr = stderr
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        Ok(CommandOutput {
            code: status.code(),
            stdout,
            stderr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_lines_split_on_carriage_returns() {
        let mut lines = Vec::new();
        let out = SystemRunner::default()
            .run(
                "sh",
                &[
                    "-c".into(),
                    "printf 'a\\rb\\nc'; echo oops >&2; exit 3".into(),
                ],
                &mut |l| lines.push(l.to_owned()),
            )
            .unwrap();
        assert_eq!(lines, ["a", "b", "c"]);
        assert_eq!(out.code, Some(3));
        assert_eq!(out.stderr, "oops\n");
        assert!(!out.success());
    }

    #[test]
    fn missing_program_is_an_error() {
        assert!(
            SystemRunner::default()
                .run("lico-no-such-tool", &[], &mut |_| {})
                .is_err()
        );
    }
}
