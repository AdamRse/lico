//! ROM games: how files found in the profiles' ROM folders become library games. One game per
//! ROM file and platform (`emulator:<platform>/<path in the folder>`), even when several
//! profiles can run it; titles are file names without `(…)`/`[…]` tags; the platform and those
//! tags (region, revision…) are automatic labels. Pure: the scanner (launchers) walks the folders.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{EmulatorProfile, Game, SourceId};

/// Attribute keys of a ROM game.
pub mod attr {
    /// Full path of the ROM file.
    pub const ROM: &str = "rom";
    /// Full file name, as on disk (tags included).
    pub const ROM_FILE: &str = "rom_file";
    /// Platform name of the profile that found it.
    pub const PLATFORM: &str = "platform";
    /// Ids of the profiles able to run it, comma separated, in preference order.
    pub const EMULATORS: &str = "emulators";
    /// Profile chosen by the user for this game (wins over `EMULATORS`).
    pub const EMULATOR: &str = "emulator";
}

/// A ROM file found by a profile's scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundRom {
    /// Id of the profile whose folder holds it.
    pub profile: String,
    /// Path inside the ROM folder, `/` separated (`ps1/Game (Disc 1).cue`).
    pub relative: String,
    /// Full path.
    pub path: PathBuf,
}

/// File name without extension and without `(…)` / `[…]` tags; the stem if nothing is left.
pub fn clean_title(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len());
    let mut depth = 0usize;
    for c in stem.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let title = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        stem.trim().to_owned()
    } else {
        title
    }
}

/// Labels taken from the `(…)` / `[…]` tags of a file name, comma lists split
/// (`"Zelda (USA, Europe) (Rev 1) [!]"` → `USA`, `Europe`, `Rev 1`). Tags without letters or
/// digits (`[!]`) are skipped.
pub fn file_tags(stem: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut current: Option<String> = None;
    for c in stem.chars() {
        match (c, current.as_mut()) {
            ('(' | '[', None) => current = Some(String::new()),
            (')' | ']', Some(_)) => {
                let tag = current.take().unwrap_or_default();
                tags.extend(
                    tag.split(',')
                        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
                        .filter(|t| t.chars().any(char::is_alphanumeric)),
                );
            }
            (_, Some(tag)) => tag.push(c),
            (_, None) => {}
        }
    }
    tags
}

/// Files listed in a `.m3u` playlist (multi-disc games), resolved from the playlist's folder.
pub fn m3u_entries(text: &str, dir: &Path) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| dir.join(l))
        .collect()
}

/// The games for `found` ROMs. `profiles` gives each profile's platform; ROMs of unknown
/// profiles are ignored. Two ROMs with the same clean title on one platform keep their full
/// file names, so they can be told apart.
pub fn rom_games(profiles: &[EmulatorProfile], found: &[FoundRom]) -> Vec<Game> {
    let by_id: BTreeMap<&str, &EmulatorProfile> =
        profiles.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut games: BTreeMap<String, Game> = BTreeMap::new();
    for rom in found {
        let Some(profile) = by_id.get(rom.profile.as_str()) else {
            continue;
        };
        let external_id = format!("{}/{}", profile.platform_key(), rom.relative);
        if let Some(game) = games.get_mut(&external_id) {
            let list = game.attributes.entry(attr::EMULATORS.into()).or_default();
            if !list.split(',').any(|p| p == profile.id) {
                list.push(',');
                list.push_str(&profile.id);
            }
            continue;
        }
        let file_name = rom
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stem = rom
            .path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut game = Game::new(SourceId::EMULATOR, &external_id, clean_title(&stem));
        game.install_dir = rom.path.parent().map(Path::to_path_buf);
        let tags = file_tags(&stem);
        game.labels.set_auto(
            std::iter::once(profile.platform_name()).chain(tags.iter().map(String::as_str)),
        );
        let attrs = [
            (attr::ROM, rom.path.to_string_lossy().into_owned()),
            (attr::ROM_FILE, file_name),
            (attr::PLATFORM, profile.platform_name().to_owned()),
            (attr::EMULATORS, profile.id.clone()),
        ];
        game.attributes
            .extend(attrs.into_iter().map(|(k, v)| (k.to_owned(), v)));
        games.insert(external_id, game);
    }
    let mut games: Vec<Game> = games.into_values().collect();
    keep_clashing_names(&mut games);
    games
}

/// Gives back their full file name (without extension) to games whose clean titles clash.
fn keep_clashing_names(games: &mut [Game]) {
    let mut count: BTreeMap<(String, String), usize> = BTreeMap::new();
    let key = |g: &Game| {
        (
            g.attribute(attr::PLATFORM).unwrap_or_default().to_owned(),
            g.title.to_lowercase(),
        )
    };
    for g in games.iter() {
        *count.entry(key(g)).or_default() += 1;
    }
    for g in games.iter_mut() {
        if count.get(&key(g)).is_some_and(|n| *n > 1)
            && let Some(file) = g.attribute(attr::ROM_FILE)
        {
            let stem = Path::new(file)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned());
            if let Some(stem) = stem {
                g.title = stem;
            }
        }
    }
}

/// Profiles able to run `game`, in order: the user's choice first, then the scan's list.
pub fn emulators_of(game: &Game) -> Vec<&str> {
    let mut ids: Vec<&str> = game.attribute(attr::EMULATOR).into_iter().collect();
    for id in game
        .attribute(attr::EMULATORS)
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProfileCommand;

    fn profile(id: &str, platform: &str) -> EmulatorProfile {
        EmulatorProfile {
            id: id.into(),
            name: id.into(),
            platform: platform.into(),
            enabled: true,
            extensions: vec!["cue".into()],
            roms_dir: None,
            command: ProfileCommand::default(),
            vars: BTreeMap::new(),
            save_paths: Vec::new(),
            bios_dir: None,
        }
    }

    fn rom(profile: &str, relative: &str) -> FoundRom {
        FoundRom {
            profile: profile.into(),
            relative: relative.into(),
            path: PathBuf::from("/roms").join(relative),
        }
    }

    #[test]
    fn clean_titles() {
        assert_eq!(
            clean_title("Super Mario World (USA) [!]"),
            "Super Mario World"
        );
        assert_eq!(clean_title("Game (Disc 1) (Rev 1)  Extra"), "Game Extra");
        assert_eq!(clean_title("(Homebrew)"), "(Homebrew)");
        assert_eq!(clean_title("Unclosed (tag"), "Unclosed");
    }

    #[test]
    fn file_tags_become_labels() {
        assert_eq!(
            file_tags("Zelda (USA, Europe) (Rev 1) [!] [ b ]"),
            ["USA", "Europe", "Rev 1", "b"]
        );
        assert_eq!(file_tags("Tobu Tobu Girl"), Vec::<String>::new());
        assert_eq!(file_tags("Unclosed (tag"), Vec::<String>::new());
    }

    #[test]
    fn m3u_lists_files_next_to_it() {
        let text = "#EXTM3U\nGame (Disc 1).cue\n\n  Game (Disc 2).cue \n";
        assert_eq!(
            m3u_entries(text, Path::new("/r/ps1")),
            [
                PathBuf::from("/r/ps1/Game (Disc 1).cue"),
                PathBuf::from("/r/ps1/Game (Disc 2).cue")
            ]
        );
    }

    #[test]
    fn one_game_per_rom_and_platform_with_every_emulator() {
        let profiles = [
            profile("duckstation", "PlayStation"),
            profile("retroarch-psx", "PlayStation"),
            profile("other", "Saturn"),
        ];
        let found = [
            rom("duckstation", "Crash (Europe).cue"),
            rom("retroarch-psx", "Crash (Europe).cue"),
            rom("other", "Crash (Europe).cue"),
            rom("unknown", "x.cue"),
        ];
        let games = rom_games(&profiles, &found);
        assert_eq!(games.len(), 2);
        let ps = &games[0];
        assert_eq!(ps.id.as_str(), "emulator:playstation/Crash (Europe).cue");
        assert_eq!(ps.title, "Crash");
        assert_eq!(ps.attribute(attr::ROM_FILE), Some("Crash (Europe).cue"));
        assert_eq!(ps.attribute(attr::PLATFORM), Some("PlayStation"));
        assert_eq!(emulators_of(ps), ["duckstation", "retroarch-psx"]);
        assert!(ps.labels.contains("PlayStation") && ps.labels.contains("Europe"));
        assert_eq!(ps.install_dir, Some(PathBuf::from("/roms")));
        assert_eq!(games[1].id.as_str(), "emulator:saturn/Crash (Europe).cue");
    }

    #[test]
    fn clashing_titles_keep_their_file_names() {
        let profiles = [profile("snes", "SNES")];
        let found = [
            rom("snes", "Zelda (USA).cue"),
            rom("snes", "eu/Zelda (Europe).cue"),
            rom("snes", "Mario (USA).cue"),
        ];
        let titles: Vec<String> = rom_games(&profiles, &found)
            .into_iter()
            .map(|g| g.title)
            .collect();
        assert_eq!(titles, ["Mario", "Zelda (USA)", "Zelda (Europe)"]);
    }

    #[test]
    fn the_users_emulator_comes_first() {
        let mut game = Game::new(SourceId::EMULATOR, "ps/x.cue", "X");
        game.attributes.insert(attr::EMULATORS.into(), "a,b".into());
        game.attributes.insert(attr::EMULATOR.into(), "b".into());
        assert_eq!(emulators_of(&game), ["b", "a"]);
    }
}
