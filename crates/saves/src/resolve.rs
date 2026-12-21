//! Turns manifest `SaveRule`s into existing paths for one game: picks the rules that apply
//! (store, OS: Linux always, Windows when the game has a Wine/Proton prefix), expands the
//! placeholders (`<base>`, `<root>`, `<home>`, `<winAppData>`, `<storeUserId>`...) for the
//! Linux home or inside the prefix, then the glob patterns (case-insensitive for Windows paths).

use std::path::{Path, PathBuf};

use lico_core::model::{GamePlaces, RuleOs, SaveRule, WinePrefix};

use crate::glob;

/// The Linux user's folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserDirs {
    pub home: PathBuf,
    pub user: String,
    /// `$XDG_DATA_HOME` or `~/.local/share`.
    pub xdg_data: PathBuf,
    /// `$XDG_CONFIG_HOME` or `~/.config`.
    pub xdg_config: PathBuf,
}

/// Where placeholders point while expanding one rule.
enum Side<'a> {
    Linux,
    Windows(&'a WinePrefix),
}

/// Existing save paths of a game from its rules; a path inside another found path is dropped.
pub fn resolve(rules: &[SaveRule], places: &GamePlaces, user: &UserDirs) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for rule in rules {
        for side in sides(rule, places) {
            if let Some(pattern) = expand(&rule.path, &side, places, user) {
                let windows = matches!(side, Side::Windows(_));
                found.extend(glob::expand(&pattern, windows));
            }
        }
    }
    keep_outermost(found)
}

/// Where `rule` applies for this game: Linux and/or Windows (inside the prefix).
fn sides<'a>(rule: &SaveRule, places: &'a GamePlaces) -> Vec<Side<'a>> {
    let store_ok =
        |store: &Option<String>| store.is_none() || store.as_deref() == places.store.as_deref();
    let mut linux = rule.when.is_empty();
    let mut windows = rule.when.is_empty();
    for when in rule.when.iter().filter(|w| store_ok(&w.store)) {
        match when.os {
            None => {
                linux = true;
                windows = true;
            }
            Some(RuleOs::Linux) => linux = true,
            Some(RuleOs::Windows) => windows = true,
            Some(RuleOs::Mac | RuleOs::Other) => {}
        }
    }
    let mut sides = Vec::new();
    if linux {
        sides.push(Side::Linux);
    }
    if let (true, Some(prefix)) = (windows, &places.prefix) {
        sides.push(Side::Windows(prefix));
    }
    sides
}

/// The rule's path with placeholders replaced (escaped for globbing), or `None` if one has no
/// value here (no install folder, Windows folder on the Linux side...).
fn expand(template: &str, side: &Side, places: &GamePlaces, user: &UserDirs) -> Option<String> {
    let path = |p: &Path| glob::escape(&p.to_string_lossy());
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('>')? + start;
        let name = &rest[start + 1..end];
        let value = match (name, side) {
            ("base", _) => path(places.install_dir.as_deref()?),
            ("game", _) => glob::escape(
                &places
                    .install_dir
                    .as_deref()?
                    .file_name()?
                    .to_string_lossy(),
            ),
            ("root", _) => path(places.store_root.as_deref()?),
            ("storeUserId", _) => "*".to_owned(),
            ("home", Side::Linux) => path(&user.home),
            ("osUserName", Side::Linux) => glob::escape(&user.user),
            ("xdgData", Side::Linux) => path(&user.xdg_data),
            ("xdgConfig", Side::Linux) => path(&user.xdg_config),
            (_, Side::Linux) => return None,
            ("osUserName", Side::Windows(p)) => glob::escape(&p.user),
            (name, Side::Windows(p)) => path(&windows_dir(name, p)?),
        };
        out.push_str(&value);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Windows folders inside a prefix.
fn windows_dir(name: &str, prefix: &WinePrefix) -> Option<PathBuf> {
    let c = &prefix.drive_c;
    let home = c.join("users").join(&prefix.user);
    Some(match name {
        "home" => home,
        "winAppData" => home.join("AppData/Roaming"),
        "winLocalAppData" => home.join("AppData/Local"),
        "winLocalAppDataLow" => home.join("AppData/LocalLow"),
        "winDocuments" => home.join("Documents"),
        "winPublic" => c.join("users/Public"),
        "winProgramData" => c.join("ProgramData"),
        "winDir" => c.join("windows"),
        _ => return None,
    })
}

/// Sorted, without duplicates nor paths inside another kept path.
fn keep_outermost(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths.dedup();
    let mut kept: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !kept.iter().any(|k| p.starts_with(k)) {
            kept.push(p);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::RuleWhen;
    use std::fs;

    fn rule(path: &str, when: &[(Option<RuleOs>, Option<&str>)]) -> SaveRule {
        SaveRule {
            path: path.into(),
            tags: vec!["save".into()],
            when: when
                .iter()
                .map(|(os, store)| RuleWhen {
                    os: *os,
                    store: store.map(str::to_owned),
                })
                .collect(),
        }
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
        user: UserDirs,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let mk = |p: &str| {
            let full = root.join(p);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, "x").unwrap();
        };
        // Steam: game folder, userdata, Proton prefix with a differently cased folder.
        mk("steam/steamapps/common/Game/Saves/slot1.sav");
        mk("steam/userdata/12345/620/remote/cloud.sav");
        mk(
            "steam/steamapps/compatdata/620/pfx/drive_c/users/steamuser/AppData/Roaming/Studio/save.dat",
        );
        mk(
            "steam/steamapps/compatdata/620/pfx/drive_c/users/steamuser/Documents/My Games/GAME/a.sav",
        );
        // Linux home.
        mk("home/.local/share/Game/save.json");
        mk("home/.config/Game/settings.ini");
        Fixture {
            user: UserDirs {
                home: root.join("home"),
                user: "adam".into(),
                xdg_data: root.join("home/.local/share"),
                xdg_config: root.join("home/.config"),
            },
            root,
            _dir: dir,
        }
    }

    fn steam_places(f: &Fixture, proton: bool) -> GamePlaces {
        GamePlaces {
            install_dir: Some(f.root.join("steam/steamapps/common/Game")),
            store_root: Some(f.root.join("steam")),
            store: Some("steam".into()),
            prefix: proton.then(|| WinePrefix {
                drive_c: f.root.join("steam/steamapps/compatdata/620/pfx/drive_c"),
                user: "steamuser".into(),
            }),
        }
    }

    fn rel(f: &Fixture, paths: Vec<PathBuf>) -> Vec<String> {
        paths
            .iter()
            .map(|p| {
                p.strip_prefix(&f.root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn proton_game_resolves_prefix_userdata_and_install_folder() {
        let f = fixture();
        let windows = Some(RuleOs::Windows);
        let rules = [
            rule("<winAppData>/Studio", &[(windows, None)]),
            rule("<winDocuments>/My Games/Game", &[(windows, None)]),
            rule(
                "<root>/userdata/<storeUserId>/620/remote",
                &[(None, Some("steam"))],
            ),
            rule("<base>/Saves/*.sav", &[(windows, Some("steam"))]),
            // Another store, Mac and a Linux path that does not exist: ignored.
            rule("<base>/Saves", &[(windows, Some("gog"))]),
            rule("<home>/Library/Game", &[(Some(RuleOs::Mac), None)]),
            rule("<xdgData>/Missing", &[(Some(RuleOs::Linux), None)]),
        ];
        assert_eq!(
            rel(&f, resolve(&rules, &steam_places(&f, true), &f.user)),
            [
                "steam/steamapps/common/Game/Saves/slot1.sav",
                "steam/steamapps/compatdata/620/pfx/drive_c/users/steamuser/AppData/Roaming/Studio",
                "steam/steamapps/compatdata/620/pfx/drive_c/users/steamuser/Documents/My Games/GAME",
                "steam/userdata/12345/620/remote",
            ]
        );
    }

    #[test]
    fn native_game_uses_the_linux_home_only() {
        let f = fixture();
        let rules = [
            rule("<xdgData>/Game", &[(Some(RuleOs::Linux), None)]),
            rule("<xdgConfig>/Game/settings.ini", &[]),
            rule("<home>/.local/share/Game/save.json", &[]),
            // Windows rule without a prefix: nothing.
            rule("<winAppData>/Studio", &[(Some(RuleOs::Windows), None)]),
        ];
        let places = GamePlaces {
            store: Some("steam".into()),
            ..steam_places(&f, false)
        };
        assert_eq!(
            rel(&f, resolve(&rules, &places, &f.user)),
            ["home/.config/Game/settings.ini", "home/.local/share/Game"]
        );
    }

    #[test]
    fn missing_places_skip_the_rule() {
        let f = fixture();
        let rules = [rule("<base>/Saves", &[]), rule("<root>/userdata", &[])];
        assert!(resolve(&rules, &GamePlaces::default(), &f.user).is_empty());
    }
}
