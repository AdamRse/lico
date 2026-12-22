//! Things that outlive the window that starts them: the login entry of the background helper
//! (`write_entry`, freedesktop autostart: Plasma, GNOME...) and programs started in a systemd scope of
//! their own (`spawn_detached`). Must not decide what to start: the caller does.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// File name of the login entry in `~/.config/autostart`.
pub const ENTRY_NAME: &str = "lico.desktop";

/// How long a detached program may live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    /// Until it ends by itself.
    Own,
    /// At most until the desktop session closes.
    DesktopSession,
}

/// Creates (`Some(program)`) or removes the entry that runs `program --background` at login.
pub fn write_entry(dir: &Path, program: Option<&Path>) -> io::Result<()> {
    let file = dir.join(ENTRY_NAME);
    match program {
        Some(program) => {
            std::fs::create_dir_all(dir)?;
            std::fs::write(file, entry(&program.to_string_lossy()))
        }
        None => match std::fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// `TryExec`: once lico is uninstalled the desktop ignores the entry.
fn entry(program: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=lico\nIcon=lico\nTerminal=false\n\
         TryExec={}\nExec={} --background\n",
        program.replace('\\', "\\\\"),
        quote(program)
    )
}

/// Quotes an `Exec` argument (Desktop Entry Specification: string escapes come on top of the
/// quoting ones, and `%` starts a field code).
fn quote(arg: &str) -> String {
    let mut out = String::from("\"");
    for c in arg.chars() {
        match c {
            '\\' => out.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Starts `program args` in its own systemd scope, so it does not end with the caller's one;
/// without systemd-run, as a plain process. `activation` is the token of the click that asked for
/// it: Wayland desktops only give the focus to a window that has one.
pub fn spawn_detached(
    program: &Path,
    args: &[&str],
    lifetime: Lifetime,
    activation: Option<&str>,
) -> io::Result<()> {
    let mut scoped = Command::new("systemd-run");
    scoped.args(["--user", "--scope", "--collect", "--quiet"]);
    scoped.arg("--slice=app.slice");
    if lifetime == Lifetime::DesktopSession {
        scoped.args(["-p", "PartOf=graphical-session.target"]);
    }
    scoped.arg("--").arg(program).args(args);
    match spawn(scoped, activation) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut plain = Command::new(program);
            plain.args(args);
            spawn(plain, activation)
        }
        other => other,
    }
}

fn spawn(mut command: Command, activation: Option<&str>) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    if let Some(token) = activation {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()?;
    // Collects its exit status: the background helper lives long and must not pile up zombies.
    std::thread::Builder::new()
        .name("lico-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_is_written_then_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("autostart");
        write_entry(&dir, Some(Path::new("/usr/bin/lico"))).unwrap();
        let text = std::fs::read_to_string(dir.join(ENTRY_NAME)).unwrap();
        assert!(text.contains("\nExec=\"/usr/bin/lico\" --background\n"));
        assert!(text.contains("\nTryExec=/usr/bin/lico\n"));
        write_entry(&dir, None).unwrap();
        assert!(!dir.join(ENTRY_NAME).exists());
        write_entry(&dir, None).unwrap();
    }

    #[test]
    fn special_characters_are_quoted() {
        assert_eq!(quote("/a b/lico"), "\"/a b/lico\"");
        assert_eq!(quote("/50%/$x"), "\"/50%%/\\\\$x\"");
    }
}
