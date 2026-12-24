//! `SshSettings`: how the NAS is reached with the system's `ssh` (host, port, user, key or
//! password), turned into ssh options, for both protocols (`sftp`, `rsync`). Also remote paths
//! as text and quoting for the arguments. Must not start anything.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// How to reach the NAS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshSettings {
    /// Host name, address or `~/.ssh/config` alias.
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    /// Private key file.
    pub key: Option<PathBuf>,
    /// Log in with a password: ssh asks the program named by `SSH_ASKPASS`, which the runner
    /// must set. Never the password itself here: arguments are visible to other users.
    pub password: bool,
    /// Without any answer for this long, a connection or transfer is given up.
    pub timeout: Duration,
    /// ssh program.
    pub ssh: String,
}

impl SshSettings {
    /// Settings for `host` with the default program and time limit.
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port: None,
            user: None,
            key: None,
            password: false,
            timeout: Duration::from_secs(15),
            ssh: "ssh".into(),
        }
    }

    pub(crate) fn timeout_secs(&self) -> u64 {
        self.timeout.as_secs().max(1)
    }

    /// Options given to ssh (the host is not one of them).
    pub(crate) fn options(&self) -> Vec<String> {
        let secs = self.timeout_secs();
        let mut options = vec![
            // First connection to a NAS: remember its key; a changed key is still refused.
            "StrictHostKeyChecking=accept-new".to_owned(),
        ];
        let login: &[&str] = match (self.password, &self.key) {
            // Never hangs on a question.
            (false, _) => &["BatchMode=yes"],
            // One try: a NAS blocks the PC after a few refused logins. The usual keys are not
            // offered first for the same reason, only one chosen by the user.
            (true, None) => &[
                "NumberOfPasswordPrompts=1",
                "PreferredAuthentications=keyboard-interactive,password",
            ],
            (true, Some(_)) => &[
                "NumberOfPasswordPrompts=1",
                "IdentitiesOnly=yes",
                "PreferredAuthentications=publickey,keyboard-interactive,password",
            ],
        };
        options.extend(login.iter().map(|o| (*o).to_owned()));
        options.push(format!("ConnectTimeout={secs}"));
        options.push(format!("ServerAliveInterval={}", secs.div_ceil(3).max(1)));
        options.push("ServerAliveCountMax=3".into());
        let mut args: Vec<String> = options
            .into_iter()
            .flat_map(|o| ["-o".to_owned(), o])
            .collect();
        if let Some(port) = self.port {
            args.extend(["-p".into(), port.to_string()]);
        }
        if let Some(key) = &self.key {
            args.extend(["-i".into(), key.to_string_lossy().into_owned()]);
        }
        if let Some(user) = &self.user {
            args.extend(["-l".into(), user.clone()]);
        }
        args
    }
}

/// Remote path as text: `~/x` and `~` are relative to the home (where ssh starts anyway).
pub(crate) fn remote_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text.starts_with('/') && text.trim_end_matches('/').is_empty() {
        return "/".to_owned();
    }
    let text = text.trim_end_matches('/');
    match text.strip_prefix("~/") {
        Some(rest) => rest.to_owned(),
        None if text == "~" || text.is_empty() => ".".to_owned(),
        None => text.to_owned(),
    }
}

/// Quotes `text` for a POSIX shell.
pub fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_carry_port_user_key_and_time_limits() {
        let mut settings = SshSettings::new("nas");
        settings.port = Some(6032);
        settings.user = Some("adam".into());
        settings.key = Some("/home/me/.ssh/my key".into());
        let args = settings.options();
        for expected in [
            "BatchMode=yes",
            "ConnectTimeout=15",
            "ServerAliveInterval=5",
            "6032",
            "/home/me/.ssh/my key",
            "adam",
        ] {
            assert!(args.iter().any(|a| a == expected), "{expected} in {args:?}");
        }
    }

    #[test]
    fn a_password_login_asks_once_and_skips_the_usual_keys() {
        let mut settings = SshSettings::new("nas");
        settings.password = true;
        let options = settings.options().join(" ");
        assert!(!options.contains("BatchMode"), "{options}");
        assert!(options.contains("NumberOfPasswordPrompts=1"), "{options}");
        assert!(!options.contains("publickey"), "{options}");
        settings.key = Some("/k".into());
        let options = settings.options().join(" ");
        assert!(options.contains("=publickey,"), "{options}");
    }

    #[test]
    fn paths_and_quotes() {
        let path = |p: &str| remote_path(Path::new(p));
        assert_eq!(path("~/lico/saves/"), "lico/saves");
        assert_eq!(
            (path("~"), path(""), path("/")),
            (".".into(), ".".into(), "/".into())
        );
        assert_eq!(path("/lico"), "/lico");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
    }
}
