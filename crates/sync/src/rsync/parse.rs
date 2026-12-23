//! Reading rsync/ssh output (C locale): progress lines (`--info=progress2`), the `--stats`
//! summary, `--list-only` listings, and which `RemoteProblem` an error output means.
//! Pure functions, tested on real output samples.

use lico_core::services::{RemoteEntry, RemoteProblem, TransferProgress, TransferReport};

/// A number printed with or without thousands separators and unit (`3,000`, `3000B`).
fn number(text: &str) -> Option<u64> {
    let digits: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// A `--info=progress2` line: `   1,234,567  45%  1.23MB/s    0:00:12 (xfr#3, to-chk=10/20)`.
pub fn progress(line: &str) -> Option<TransferProgress> {
    let mut parts = line.split_whitespace();
    let bytes = number(parts.next()?)?;
    let percent = parts.next()?.strip_suffix('%')?.parse::<u8>().ok()?;
    Some(TransferProgress {
        bytes,
        percent: percent.min(100),
    })
}

/// Files and bytes copied, from the `--stats` summary.
pub fn stats(stdout: &str) -> TransferReport {
    let mut report = TransferReport::default();
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("Number of regular files transferred:") {
            report.files = number(rest.trim()).unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("Total transferred file size:") {
            report.bytes = rest.split_whitespace().next().and_then(number).unwrap_or(0);
        }
    }
    report
}

/// Entries of a `--list-only` listing of one folder (`.` skipped):
/// `drwxr-xr-x          4,096 2026/12/22 10:41:13 name with spaces`.
pub fn listing(stdout: &str) -> Vec<RemoteEntry> {
    stdout.lines().filter_map(list_line).collect()
}

fn list_line(line: &str) -> Option<RemoteEntry> {
    // Four fields (mode, size, date, time), then the name, which may contain spaces.
    let mut rest = line;
    let mut fields = Vec::with_capacity(4);
    for _ in 0..4 {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        fields.push(&rest[..end]);
        rest = &rest[end..];
    }
    let name = rest.strip_prefix(' ')?;
    let mode = fields[0];
    if name.is_empty() || name == "." || mode.len() != 10 {
        return None;
    }
    Some(RemoteEntry {
        name: name.to_owned(),
        is_dir: mode.starts_with('d'),
        size: number(fields[1])?,
    })
}

/// A listing error that only means the folder does not exist (yet).
pub fn is_missing(stderr: &str) -> bool {
    stderr.contains("No such file or directory") || stderr.contains("change_dir")
}

/// What an ssh/rsync failure means for the user. `code` is the exit code.
pub fn problem(code: Option<i32>, stderr: &str) -> RemoteProblem {
    let has = |s: &str| stderr.contains(s);
    if has("Host key verification failed") || has("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        RemoteProblem::HostKey
    } else if stderr
        .split("Permission denied (")
        .skip(1)
        // `(13)` is rsync refused by a file or folder, not the login.
        .any(|rest| !rest.starts_with("13)"))
        || has("Too many authentication failures")
    {
        RemoteProblem::Login
    } else if has("No space left on device") || has("Disk quota exceeded") {
        RemoteProblem::NoSpace
    } else if has("command not found")
        || has("rsync: not found")
        || has("rsync service is not enabled")
        || code == Some(127)
    {
        RemoteProblem::NoTool
    } else if has("Could not resolve hostname")
        || has("Connection timed out")
        || has("Connection refused")
        || has("No route to host")
        || has("Network is unreachable")
        || has("Operation timed out")
        || has("timed out")
        || has("Connection closed by")
        || has("connection unexpectedly closed")
        || code == Some(255)
    {
        RemoteProblem::Unreachable
    } else {
        RemoteProblem::Failed
    }
}

/// The last few lines of an error output (enough to understand, short enough to show).
pub fn detail(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines[lines.len().saturating_sub(3)..].join(" / ")
}

/// Quotes `text` for the remote POSIX shell.
pub fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_progress_lines() {
        let p = progress("      1,234,567  45%    1.23MB/s    0:00:12 (xfr#3, to-chk=10/20)");
        assert_eq!(
            p,
            Some(TransferProgress {
                bytes: 1_234_567,
                percent: 45
            })
        );
        assert_eq!(
            progress("          32768 100%   0.00kB/s    0:00:00")
                .unwrap()
                .percent,
            100
        );
        assert_eq!(
            progress("           3000B 100%       0B/s    0:00:00")
                .unwrap()
                .bytes,
            3000
        );
        assert_eq!(progress("sending incremental file list"), None);
        assert_eq!(progress(""), None);
    }

    #[test]
    fn reads_stats() {
        let out = "\nNumber of files: 4 (reg: 3, dir: 1)\nNumber of created files: 3\n\
                   Number of regular files transferred: 3\nTotal file size: 2,048 bytes\n\
                   Total transferred file size: 1,536 bytes\nLiteral data: 1,536 bytes\n";
        assert_eq!(
            stats(out),
            TransferReport {
                files: 3,
                bytes: 1536
            }
        );
        assert_eq!(stats(""), TransferReport::default());
    }

    #[test]
    fn reads_listings() {
        let out = "drwxr-xr-x          4,096 2026/12/22 10:41:13 .\n\
                   -rw-r--r--             12 2026/12/22 10:41:13 1766400000000-after-game.tar.gz\n\
                   drwxr-xr-x           4096 2026/12/22 10:41:13 My Game  2\n\
                   skipping non-regular file \"x\"\n";
        let entries = listing(out);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "1766400000000-after-game.tar.gz");
        assert_eq!((entries[0].size, entries[0].is_dir), (12, false));
        assert_eq!(entries[1].name, "My Game  2");
        assert!(entries[1].is_dir);
    }

    #[test]
    fn explains_failures() {
        let p = |code, err| problem(Some(code), err);
        assert_eq!(
            p(
                255,
                "ssh: Could not resolve hostname din: Name or service not known"
            ),
            RemoteProblem::Unreachable
        );
        assert_eq!(
            p(
                255,
                "ssh: connect to host 192.168.1.20 port 22: Connection timed out"
            ),
            RemoteProblem::Unreachable
        );
        assert_eq!(
            p(255, "adam@nas: Permission denied (publickey,password)."),
            RemoteProblem::Login
        );
        assert_eq!(
            p(255, "Host key verification failed."),
            RemoteProblem::HostKey
        );
        assert_eq!(
            p(127, "sh: rsync: command not found"),
            RemoteProblem::NoTool
        );
        assert_eq!(
            p(
                11,
                "rsync: write failed on \"x\": No space left on device (28)"
            ),
            RemoteProblem::NoSpace
        );
        assert_eq!(
            p(
                23,
                "rsync: [receiver] mkstemp \"/x\" failed: Permission denied (13)"
            ),
            RemoteProblem::Failed
        );
        assert_eq!(p(23, "rsync: some files vanished"), RemoteProblem::Failed);
        assert_eq!(detail("a\n\nb\nc\nd\n"), "b / c / d");
    }

    #[test]
    fn quotes_for_the_shell() {
        assert_eq!(sh_quote("lico/saves"), "'lico/saves'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
    }
}
