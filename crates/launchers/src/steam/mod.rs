//! Steam source: library scan (`SteamScanner`), launcher (`SteamLauncher`, follows Steam's
//! `reaper` of the game through `ProcessTable`) and text VDF reader (`vdf`).
//! Steam folders are only read, never written.

use std::ffi::OsStr;
use std::path::Path;

pub mod launch;
pub mod library;
pub mod procs;
pub mod vdf;

pub use launch::SteamLauncher;
pub use library::SteamScanner;
pub use procs::{ProcFs, ProcessTable};

/// Flatpak id of Steam, used when only the Flatpak Steam is installed.
const FLATPAK_ID: &str = "com.valvesoftware.Steam";

/// Command starting Steam: `steam` from `path_var` (`$PATH`), else the Flatpak Steam if its
/// folder exists under `home`, else plain `steam` (the launch error will say it is missing).
pub fn steam_command(path_var: Option<&OsStr>, home: Option<&Path>) -> Vec<String> {
    let native = path_var.and_then(|p| crate::runners::find_in_path(p, "steam"));
    let flatpak = home.is_some_and(|h| h.join(".var/app").join(FLATPAK_ID).is_dir());
    if native.is_none() && flatpak {
        ["flatpak", "run", FLATPAK_ID].map(String::from).to_vec()
    } else {
        vec!["steam".into()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_native_steam_then_flatpak() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        std::fs::create_dir_all(home.join(".var/app/com.valvesoftware.Steam")).unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(
            steam_command(Some(bin.as_os_str()), Some(&home)),
            vec!["flatpak", "run", FLATPAK_ID]
        );
        let steam = bin.join("steam");
        std::fs::write(&steam, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&steam, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            steam_command(Some(bin.as_os_str()), Some(&home)),
            vec!["steam"]
        );
        assert_eq!(steam_command(None, None), vec!["steam"]);
    }
}
