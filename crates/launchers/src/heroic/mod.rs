//! Heroic source: games Heroic installed from Epic (legendary), GOG (gogdl) and Amazon (nile),
//! each store its own lico source (`epic`, `gog`, `amazon`). Heroic folders are only read;
//! games are launched by the store tools directly, Heroic itself is never started.
//! `library` scans, `settings` reads per-game settings, `launch` builds and runs the command.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use lico_core::model::SourceId;

pub mod launch;
pub mod library;
pub mod settings;

pub use launch::HeroicLauncher;
pub use library::HeroicScanner;

/// Flatpak id of Heroic.
const FLATPAK_ID: &str = "com.heroicgameslauncher.hgl";

/// Folder of the store tools inside a Heroic install.
const TOOLS_DIR: &str = "resources/app.asar.unpacked/build/bin/x64/linux";

/// A store Heroic manages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    Epic,
    Gog,
    Amazon,
}

impl Store {
    pub const ALL: [Store; 3] = [Store::Epic, Store::Gog, Store::Amazon];

    /// The lico source of the store's games.
    pub fn source(self) -> SourceId {
        match self {
            Store::Epic => SourceId::EPIC,
            Store::Gog => SourceId::GOG,
            Store::Amazon => SourceId::AMAZON,
        }
    }

    /// Program launching the store's games.
    pub fn tool(self) -> &'static str {
        match self {
            Store::Epic => "legendary",
            Store::Gog => "gogdl",
            Store::Amazon => "nile",
        }
    }

    /// Heroic's runner name (file names, `umu.json` keys).
    pub fn runner(self) -> &'static str {
        match self {
            Store::Epic => "legendary",
            Store::Gog => "gog",
            Store::Amazon => "nile",
        }
    }

    /// Store code given to Proton's game fixes (`STORE`).
    pub fn fixes_store(self) -> &'static str {
        match self {
            Store::Epic => "egs",
            Store::Gog => "gog",
            Store::Amazon => "amazon",
        }
    }

    /// Key of Heroic's setting for a custom tool path.
    fn alt_bin_key(self) -> &'static str {
        match self {
            Store::Epic => "altLegendaryBin",
            Store::Gog => "altGogdlBin",
            Store::Amazon => "altNileBin",
        }
    }
}

/// Heroic configuration folders to look at: `custom` first (`[sources.heroic] path`), then
/// the native and Flatpak ones. Missing folders are kept (the scanner skips them).
pub fn default_config_dirs(custom: Option<PathBuf>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = custom.into_iter().collect();
    if let Some(home) = home {
        dirs.push(home.join(".config/heroic"));
        dirs.push(home.join(".var/app").join(FLATPAK_ID).join("config/heroic"));
    }
    dirs
}

/// Heroic install folders whose bundled store tools may be used: native packages, then the
/// Flatpak system and user installs.
pub fn default_installs(home: Option<&Path>) -> Vec<PathBuf> {
    let flatpak = |base: PathBuf| {
        base.join(FLATPAK_ID)
            .join("current/active/files/bin/heroic")
    };
    let mut installs = vec![
        PathBuf::from("/opt/Heroic"),
        PathBuf::from("/usr/lib/heroic"),
        PathBuf::from("/usr/share/heroic"),
        flatpak(PathBuf::from("/var/lib/flatpak/app")),
    ];
    if let Some(home) = home {
        installs.push(flatpak(home.join(".local/share/flatpak/app")));
    }
    installs
}

/// Where the store tool is: Heroic's custom path setting, the tools bundled with one of
/// `installs`, then `$PATH`. First existing one wins.
pub fn find_tool(
    store: Store,
    config_dir: &Path,
    installs: &[PathBuf],
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    let custom = settings::read_json(&config_dir.join("config.json"))
        .ok()
        .and_then(|cfg| {
            cfg.pointer(&format!("/defaultSettings/{}", store.alt_bin_key()))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        });
    custom
        .into_iter()
        .chain(
            installs
                .iter()
                .map(|i| i.join(TOOLS_DIR).join(store.tool())),
        )
        .find(|p| p.is_file())
        .or_else(|| path_var.and_then(|p| crate::runners::find_in_path(p, store.tool())))
}

/// Quotes `word` for the tools' `--wrapper` option (split shell-like by Python `shlex`).
pub fn shell_quote(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+=:,@%".contains(&b));
    if safe {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// Test Heroic folder built from `tests/fixtures/heroic`.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::path::{Path, PathBuf};

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/heroic");

    /// Copies the fixture Heroic folder to `<tmp>/heroic` with `@GAMES@` = `<tmp>/Games`, and
    /// creates the install folders of the listed games (not `Deleted`).
    pub fn heroic_tree(tmp: &Path) -> PathBuf {
        let games = tmp.join("Games");
        let root = tmp.join("heroic");
        copy_dir(Path::new(FIXTURES), &root, &games.to_string_lossy());
        for dir in [
            "AlbaAWildlifeAdventusiuFk",
            "Desperados Wanted Dead or Alive",
            "IXION",
            "Unknown Title Game",
            "Calico",
        ] {
            std::fs::create_dir_all(games.join(dir)).unwrap();
        }
        std::fs::write(
            games.join("IXION/goggame-2014295976.info"),
            r#"{"gameId": "2014295976", "name": "IXION"}"#,
        )
        .unwrap();
        root
    }

    fn copy_dir(from: &Path, to: &Path, games: &str) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_dir(&entry.path(), &target, games);
            } else {
                let text = std::fs::read_to_string(entry.path()).unwrap();
                std::fs::write(target, text.replace("@GAMES@", games)).unwrap();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_folders() {
        let installs = default_installs(Some(Path::new("/home/u")));
        assert_eq!(installs[0], PathBuf::from("/opt/Heroic"));
        assert_eq!(
            installs.last().unwrap(),
            &PathBuf::from(
                "/home/u/.local/share/flatpak/app/com.heroicgameslauncher.hgl/current/active/files/bin/heroic"
            )
        );
    }

    #[test]
    fn config_dirs_custom_first() {
        let dirs = default_config_dirs(Some("/x".into()), Some(Path::new("/home/u")));
        assert_eq!(
            dirs,
            [
                PathBuf::from("/x"),
                "/home/u/.config/heroic".into(),
                "/home/u/.var/app/com.heroicgameslauncher.hgl/config/heroic".into()
            ]
        );
        assert!(default_config_dirs(None, None).is_empty());
    }

    #[test]
    fn quotes_words_for_shlex() {
        assert_eq!(shell_quote("/usr/bin/proton"), "/usr/bin/proton");
        assert_eq!(shell_quote("/a b/proton"), "'/a b/proton'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn finds_tools_from_heroic_setting_then_path() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path().join("heroic");
        std::fs::create_dir_all(&cfg).unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = |p: &Path| {
            std::fs::write(p, "#!/bin/sh\n").unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        exe(&bin.join("gogdl"));
        let installs = [tmp.path().join("opt/Heroic")];
        let found = find_tool(Store::Gog, &cfg, &installs, Some(bin.as_os_str()));
        assert_eq!(found, Some(bin.join("gogdl")));
        let bundled = installs[0].join(TOOLS_DIR);
        std::fs::create_dir_all(&bundled).unwrap();
        exe(&bundled.join("gogdl"));
        let found = find_tool(Store::Gog, &cfg, &installs, Some(bin.as_os_str()));
        assert_eq!(found, Some(bundled.join("gogdl")));
        let custom = tmp.path().join("my-gogdl");
        exe(&custom);
        std::fs::write(
            cfg.join("config.json"),
            format!(
                r#"{{"defaultSettings": {{"altGogdlBin": "{}"}}}}"#,
                custom.display()
            ),
        )
        .unwrap();
        let found = find_tool(Store::Gog, &cfg, &installs, Some(bin.as_os_str()));
        assert_eq!(found, Some(custom));
        assert_eq!(find_tool(Store::Amazon, &cfg, &installs, None), None);
    }
}
