//! What a game is called and which folder is its own, from the path of its program: `game_folder`
//! goes up from the technical folders (`Binaries/Win64`), `guess_title` chooses the best name.
//! Pure, no I/O.

use std::path::{Path, PathBuf};

use super::programs::letters;

/// Folders inside a game, never its own.
const TECHNICAL: [&str; 19] = [
    "binaries", "win64", "win32", "windows", "win", "wingdk", "linux", "linux64", "bin", "bin32",
    "bin64", "x64", "x86", "x86_64", "release", "retail", "system", "game", "build",
];
/// Names of programs that say nothing of the game, whole.
const VAGUE: [&str; 14] = [
    "game",
    "start",
    "run",
    "launch",
    "launcher",
    "play",
    "main",
    "app",
    "client",
    "setup",
    "install",
    "installer",
    "nw",
    "unknown",
];
/// Product names left by the tools that make games.
const TOOLKITS: [&str; 8] = [
    "bootstrappackagedgame",
    "unrealengine",
    "unityplayer",
    "electron",
    "nwjs",
    "godotengine",
    "rpgmaker",
    "microsoftwindows",
];
/// Ends of program names telling the system they are made for.
const ENDS: [&str; 17] = [
    "installer for",
    "setup for",
    "win64 shipping",
    "wingdk shipping",
    "linux shipping",
    "shipping",
    "x86 64",
    "win64",
    "win32",
    "windows",
    "linux",
    "x64",
    "x86",
    "64bit",
    "32bit",
    "setup",
    "installer",
];

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The folder of the game started by `program`.
pub fn game_folder(program: &Path) -> PathBuf {
    let mut folder = program.parent().unwrap_or(Path::new("/"));
    let mut unreal = false;
    while TECHNICAL.contains(&name(folder).to_lowercase().as_str()) {
        unreal |= name(folder).eq_ignore_ascii_case("binaries");
        let Some(parent) = folder.parent().filter(|p| p.parent().is_some()) else {
            break;
        };
        folder = parent;
    }
    // Unreal Engine: `<game>/<code name>/Binaries/Win64`.
    if unreal && let Some(parent) = folder.parent().filter(|p| p.parent().is_some()) {
        folder = parent;
    }
    folder.to_owned()
}

/// `HollowLantern-Win64-Shipping` → `Hollow Lantern`, `Alba_v1.5` → `Alba`.
fn clean(name: &str) -> String {
    let mut spaced = String::new();
    let mut before = ' ';
    for c in name.chars() {
        // A dot between digits is a version.
        let c = if matches!(c, '_' | '-') { ' ' } else { c };
        if c.is_uppercase() && before.is_lowercase() {
            spaced.push(' ');
        }
        spaced.push(c);
        before = c;
    }
    let is_version = |word: &str| {
        let number = word.trim_start_matches(['v', 'V']);
        let digits = number.starts_with(|c: char| c.is_ascii_digit());
        digits && (number.contains('.') || number.len() < word.len())
    };
    let words = spaced.split_whitespace();
    let mut kept: Vec<&str> = Vec::new();
    for word in words {
        if !kept.is_empty() && is_version(word) {
            break;
        }
        kept.push(word);
    }
    without_ends(&kept.join(" "))
}

fn without_ends(title: &str) -> String {
    let mut title = title.to_owned();
    while let Some(end) = ENDS
        .iter()
        .find(|end| title.to_lowercase().ends_with(&format!(" {end}")))
    {
        title.truncate(title.len() - end.len() - 1);
    }
    title
}

fn says_something(name: &str) -> bool {
    let plain = letters(name);
    name.chars().any(char::is_alphanumeric)
        && !VAGUE.contains(&plain.as_str())
        && !TOOLKITS.iter().any(|t| plain.starts_with(t))
}

/// The title of the game started by `program`; `product`: the name in the program's resources.
pub fn guess_title(program: &Path, product: Option<&str>) -> String {
    let folder = game_folder(program);
    let deep = program.parent() != Some(folder.as_path());
    let folder = clean(&name(&folder));
    let file = program.file_stem().unwrap_or_default().to_string_lossy();
    let stem = clean(&file);
    let product = product
        .map(|p| without_ends(p.replace(['™', '®', '©'], "").trim()))
        .filter(|p| says_something(p));
    // Deep in its folder, a program often has the code name of the project.
    if deep && says_something(&folder) {
        return folder;
    }
    if let Some(product) = product {
        return product;
    }
    let (short, long) = (letters(&stem), letters(&folder));
    let alike = short.len() > 2 && long.starts_with(&short) || short == long;
    if says_something(&folder) && (alike || !says_something(&stem)) {
        return folder;
    }
    if stem.is_empty() {
        file.into_owned()
    } else {
        stem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_folder_is_above_technical_ones() {
        let f = |p: &str| game_folder(Path::new(p)).display().to_string();
        assert_eq!(f("/g/Alba/Alba.exe"), "/g/Alba");
        assert_eq!(f("/g/Alba/bin/x64/a.exe"), "/g/Alba");
        assert_eq!(
            f("/g/REANIMAL/Everholm/Binaries/Win64/Everholm.exe"),
            "/g/REANIMAL"
        );
        assert_eq!(f("/bin/a"), "/bin");
    }

    #[test]
    fn titles() {
        let t = |p: &str, product: Option<&str>| guess_title(Path::new(p), product);
        assert_eq!(
            t(
                "/g/REANIMAL/Everholm/Binaries/Win64/E.exe",
                Some("Everholm")
            ),
            "REANIMAL"
        );
        assert_eq!(t("/dl/celeste.exe", Some("Celeste®")), "Celeste");
        assert_eq!(
            t(
                "/dl/HollowLantern-Win64-Shipping.exe",
                Some("BootstrapPackagedGame")
            ),
            "Hollow Lantern"
        );
        assert_eq!(
            t("/g/Hollow Lantern v1.5/hollow.exe", None),
            "Hollow Lantern"
        );
        assert_eq!(t("/g/Alba A Wildlife/start.sh", None), "Alba A Wildlife");
        assert_eq!(t("/dl/Celeste-1.4-x86_64.AppImage", None), "Celeste");
        assert_eq!(t("/dl/SuperTux_v0.6.3.AppImage", None), "Super Tux");
        assert_eq!(t("/dl/quest-setup.exe", Some("Quest Installer")), "Quest");
        assert_eq!(
            t("/dl/ottd.exe", Some("OpenTTD Installer for Windows")),
            "OpenTTD"
        );
        assert_eq!(t("/dl/2048.exe", None), "2048");
        assert_eq!(t("/dl/supertux.x86_64", None), "supertux");
        assert_eq!(t("/g/Portal 2/portal2.exe", None), "Portal 2");
    }
}
