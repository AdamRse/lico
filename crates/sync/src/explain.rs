//! What the error output of ssh and rsync (C locale) means for the user: `problem` gives the
//! `RemoteProblem`, `detail` the lines worth showing. Pure functions, tested on real samples.

use lico_core::services::RemoteProblem;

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
    } else if has("Permission denied (13)") {
        RemoteProblem::Denied
    } else if has("No space left on device") || has("Disk quota exceeded") {
        RemoteProblem::NoSpace
    } else if has("command not found")
        || has("rsync: not found")
        || has("rsync service is not enabled")
        || has("subsystem request failed")
        // A Synology's answer to an account without a shell, once logged in: a refused login
        // also says `Permission denied (<methods>)`, handled above.
        || has("Permission denied, please try again")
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

#[cfg(test)]
mod tests {
    use super::*;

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
            RemoteProblem::Denied
        );
        assert_eq!(
            p(255, "subsystem request failed on channel 0"),
            RemoteProblem::NoTool
        );
        // Synology, account that is not an administrator (the first lines are only a warning).
        let refused = "** WARNING: connection is not using a post-quantum key exchange algorithm.\n\
             Permission denied, please try again.\n\
             rsync: connection unexpectedly closed (0 bytes received so far) [Receiver]";
        assert_eq!(p(12, refused), RemoteProblem::NoTool);
        assert_eq!(
            p(
                255,
                "Permission denied, please try again.\nlico@nas: Permission denied (password)."
            ),
            RemoteProblem::Login
        );
        assert_eq!(p(23, "rsync: some files vanished"), RemoteProblem::Failed);
        assert_eq!(detail("a\n\nb\nc\nd\n"), "b / c / d");
    }
}
