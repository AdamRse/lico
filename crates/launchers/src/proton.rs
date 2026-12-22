//! Makes Proton usable outside Steam's runtime container: Proton puts its own old libraries
//! before the system's, which stops the system's SDL, the library Wine reads gamepads with, from
//! loading (no gamepad in the game). `use_host_libraries` preloads the system's copy instead.

use std::path::{Path, PathBuf};

use lico_core::model::LaunchSpec;

/// The library Proton bundles in a version too old for the system's SDL 3.
const XKBCOMMON: &str = "libxkbcommon.so.0";
/// 64-bit library folders: Debian/Ubuntu, Fedora/openSUSE, Arch.
const LIB_DIRS: [&str; 3] = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"];
const PRELOAD: &str = "LD_PRELOAD";

/// The system's 64-bit libxkbcommon, if found.
pub fn host_xkbcommon() -> Option<PathBuf> {
    find_library(&LIB_DIRS.map(Path::new))
}

fn find_library(dirs: &[&Path]) -> Option<PathBuf> {
    dirs.iter().map(|d| d.join(XKBCOMMON)).find(|p| p.is_file())
}

/// Preloads `library` when `spec` runs Proton, after what the user preloads.
pub fn use_host_libraries(spec: &mut LaunchSpec, library: Option<&Path>) {
    let Some(library) = library.filter(|_| spec.env.contains_key("STEAM_COMPAT_DATA_PATH")) else {
        return;
    };
    let preload = spec.env.entry(PRELOAD.into()).or_default();
    if !preload.is_empty() {
        preload.push(':');
    }
    preload.push_str(&library.to_string_lossy());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preloads_for_proton_only_and_keeps_the_users_libraries() {
        let lib = Some(Path::new("/lib/x.so"));
        let mut native = LaunchSpec::new("game");
        use_host_libraries(&mut native, lib);
        assert!(native.env.is_empty());

        let mut proton = LaunchSpec::new("proton");
        proton
            .env
            .insert("STEAM_COMPAT_DATA_PATH".into(), "/pfx".into());
        let mut mine = proton.clone();
        use_host_libraries(&mut proton, None);
        assert!(!proton.env.contains_key(PRELOAD));
        use_host_libraries(&mut proton, lib);
        assert_eq!(proton.env[PRELOAD], "/lib/x.so");
        mine.env.insert(PRELOAD.into(), "/mine.so".into());
        use_host_libraries(&mut mine, lib);
        assert_eq!(mine.env[PRELOAD], "/mine.so:/lib/x.so");
    }

    #[test]
    fn finds_the_first_library() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        assert_eq!(find_library(&[&a, &b]), None);
        std::fs::write(b.join(XKBCOMMON), "").unwrap();
        assert_eq!(find_library(&[&a, &b]), Some(b.join(XKBCOMMON)));
    }
}
