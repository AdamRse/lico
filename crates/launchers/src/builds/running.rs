//! Games running on this PC, whoever started them, read from `/proc` (~1 ms): the Proton builds
//! thread rests meanwhile, and the prefix of a running game is not exchanged. Read-only.

use std::path::Path;

/// Whether a game started by Steam, or through Proton, runs.
pub fn game_runs() -> bool {
    processes().any(|dir| {
        let args = read_list(&dir.join("cmdline"));
        args.iter().any(|a| a == "SteamLaunch")
            || read_list(&dir.join("environ"))
                .iter()
                .any(|v| v.starts_with("STEAM_COMPAT_DATA_PATH="))
    })
}

/// Whether a program runs in the Proton `prefix`.
pub fn uses_prefix(prefix: &Path) -> bool {
    let trimmed = |value: &str| value.trim_end_matches('/').to_owned();
    let prefix = trimmed(&prefix.to_string_lossy());
    let wanted = [
        format!("STEAM_COMPAT_DATA_PATH={prefix}"),
        format!("WINEPREFIX={prefix}/pfx"),
    ];
    processes().any(|dir| {
        read_list(&dir.join("environ"))
            .iter()
            .any(|v| wanted.contains(&trimmed(v)))
    })
}

fn processes() -> impl Iterator<Item = std::path::PathBuf> {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .map(|e| e.path())
}

/// A zero-separated file of `/proc`; empty for other users' processes.
fn read_list(file: &Path) -> Vec<String> {
    std::fs::read(file)
        .map(|raw| {
            raw.split(|b| *b == 0)
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn sees_programs_in_a_prefix() {
        let prefix = Path::new("/tmp/lico test prefix");
        assert!(!uses_prefix(prefix));
        let mut child = Command::new("sleep")
            .arg("30")
            .env("WINEPREFIX", "/tmp/lico test prefix/pfx/")
            .spawn()
            .unwrap();
        // The environment is there once the program is started.
        let seen = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            uses_prefix(prefix)
        });
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(seen);
    }
}
