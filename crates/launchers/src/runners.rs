//! Finds Wine and Proton builds on the system, for the store-less game editor: `wine` in
//! `$PATH`, Proton builds in Steam's `compatibilitytools.d` (GE-Proton...) and
//! `steamapps/common/Proton*`, and lico's own (`builds`). Read-only directory listing, done once when the editor needs it.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use lico_core::model::{DetectedRunner, RunnerKind};

/// Usual Steam install folders under `home` (native and Flatpak).
pub fn default_steam_roots(home: &Path) -> Vec<PathBuf> {
    [
        ".steam/steam",
        ".local/share/Steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ]
    .iter()
    .map(|p| home.join(p))
    .collect()
}

/// The first existing Steam folder of `roots`.
pub fn find_steam_root(roots: &[PathBuf]) -> Option<PathBuf> {
    roots.iter().find(|r| r.join("steamapps").is_dir()).cloned()
}

/// Wine from `path_var` (the `$PATH` value), then Proton builds of `steam_roots`, newest
/// names first, `own` being lico's folder of builds. The same build reached through two roots (symlinks) is listed once.
pub fn detect(
    path_var: Option<&OsStr>,
    steam_roots: &[PathBuf],
    own: Option<&Path>,
) -> Vec<DetectedRunner> {
    let mut found = Vec::new();
    if let Some(wine) = path_var.and_then(|p| find_in_path(p, "wine")) {
        found.push(DetectedRunner {
            kind: RunnerKind::Wine,
            name: "Wine".into(),
            path: wine,
        });
    }
    let mut seen = BTreeSet::new();
    let mut protons = Vec::new();
    let steam = steam_roots.iter().flat_map(|root| {
        [
            (root.join("compatibilitytools.d"), ""),
            (root.join("steamapps/common"), "Proton"),
        ]
    });
    // lico's folder also holds builds being unpacked, under hidden names.
    let own = own.map(|dir| (dir.to_owned(), "GE-Proton"));
    for (dir, start) in steam.chain(own) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let script = entry.path().join("proton");
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(start) || !script.is_file() {
                continue;
            }
            let key = std::fs::canonicalize(&script).unwrap_or_else(|_| script.clone());
            if seen.insert(key) {
                protons.push(DetectedRunner {
                    kind: RunnerKind::Proton,
                    name,
                    path: script,
                });
            }
        }
    }
    protons.sort_by(|a, b| b.name.cmp(&a.name));
    found.extend(protons);
    found
}

/// The executable `program` in the folders of `path_var` (a `$PATH` value).
pub(crate) fn find_in_path(path_var: &OsStr, program: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path_var)
        .map(|dir| dir.join(program))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn touch(path: &Path, executable: bool) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "#!/bin/sh\n").unwrap();
        let mode = if executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn finds_wine_and_proton_builds() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        touch(&bin.join("wine"), true);
        let steam = tmp.path().join("steam");
        touch(
            &steam.join("compatibilitytools.d/GE-Proton10-34/proton"),
            true,
        );
        touch(
            &steam.join("compatibilitytools.d/GE-Proton9-20/proton"),
            true,
        );
        touch(&steam.join("compatibilitytools.d/broken/readme"), false);
        touch(&steam.join("steamapps/common/Proton 9.0/proton"), true);
        touch(&steam.join("steamapps/common/Some Game/proton"), true);
        std::os::unix::fs::symlink(&steam, tmp.path().join("link")).unwrap();

        let path_var = std::env::join_paths([tmp.path().join("nowhere"), bin.clone()]).unwrap();
        let roots = vec![
            steam.clone(),
            tmp.path().join("link"),
            tmp.path().join("missing"),
        ];
        let own = tmp.path().join("own");
        touch(&own.join("GE-Proton11-19/proton"), true);
        touch(&own.join(".new-GE-Proton11-20/proton"), true);
        let found = detect(Some(&path_var), &roots, Some(&own));
        let names: Vec<&str> = found.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Wine",
                "Proton 9.0",
                "GE-Proton9-20",
                "GE-Proton11-19",
                "GE-Proton10-34"
            ]
        );
        assert_eq!(found[0].kind, RunnerKind::Wine);
        assert_eq!(found[0].path, bin.join("wine"));
        assert!(found[1..].iter().all(|r| r.kind == RunnerKind::Proton));
    }

    #[test]
    fn ignores_non_executable_wine() {
        let tmp = tempfile::tempdir().unwrap();
        touch(&tmp.path().join("wine"), false);
        assert!(detect(Some(tmp.path().as_os_str()), &[], None).is_empty());
        assert!(detect(None, &[], None).is_empty());
    }

    #[test]
    fn steam_root_needs_steamapps() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        std::fs::create_dir_all(b.join("steamapps")).unwrap();
        std::fs::create_dir_all(&a).unwrap();
        assert_eq!(find_steam_root(&[a, b.clone()]), Some(b));
        assert_eq!(
            default_steam_roots(Path::new("/h"))[0],
            PathBuf::from("/h/.steam/steam")
        );
    }
}
