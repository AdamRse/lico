//! Reading rsync/ssh output (C locale): progress lines (`--info=progress2`), the `--stats`
//! summary, `--list-only` listings (times in UTC, see the runner).
//! Pure functions, tested on real output samples.

use std::time::SystemTime;

use lico_core::model::date;
use lico_core::services::{RemoteEntry, TransferProgress, TransferReport};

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
    // Links and special files are neither files nor folders to copy.
    if name.is_empty() || name == "." || mode.len() != 10 || !mode.starts_with(['d', '-']) {
        return None;
    }
    Some(RemoteEntry {
        name: name.to_owned(),
        is_dir: mode.starts_with('d'),
        size: number(fields[1])?,
        modified: date::parse_utc(&format!("{}T{}Z", fields[2].replace('/', "-"), fields[3]))
            .unwrap_or(SystemTime::UNIX_EPOCH),
    })
}

/// A listing error that only means the folder does not exist (yet).
pub fn is_missing(stderr: &str) -> bool {
    stderr.contains("No such file or directory") || stderr.contains("change_dir")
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
                   lrwxrwxrwx              3 2026/12/22 10:41:13 link -> a\n\
                   skipping non-regular file \"x\"\n";
        let entries = listing(out);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "1766400000000-after-game.tar.gz");
        assert_eq!((entries[0].size, entries[0].is_dir), (12, false));
        assert_eq!(entries[1].name, "My Game  2");
        assert!(entries[1].is_dir);
        assert_eq!(
            entries[0].modified,
            date::parse_utc("2026-12-22T10:41:13Z").unwrap()
        );
    }
}
