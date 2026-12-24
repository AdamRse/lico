//! Which file starts a game or an emulator, among the files of its folder: `likely_programs`
//! sorts the candidates by name and place, leaving out installers and tools; `start_with` sets
//! the choice on a store-less game. Pure: the caller tells which files are executables.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use super::{DetectedRunner, Game, NativeGame, RunnerKind, text};

/// Parts of names of programs that never are the game.
const TOOLS: [&str; 17] = [
    "unins",
    "setup",
    "install",
    "redist",
    "vcredist",
    "directx",
    "dxweb",
    "dotnet",
    "crash",
    "report",
    "helper",
    "cleanup",
    "touchup",
    "updater",
    "benchmark",
    "config",
    "openal",
];

/// A file that may be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Path inside the folder.
    pub path: PathBuf,
    pub size: u64,
}

/// Whether `path` is a Windows program.
pub fn is_windows(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Letters and digits only, to compare names written differently.
pub fn letters(name: &str) -> String {
    text::slug(name).replace('-', "")
}

/// Whether the name of `path` is one of a tool or an installer, not of the game `title`.
pub fn is_tool(path: &Path, title: &str) -> bool {
    let (title, text) = (letters(title), path.to_string_lossy().to_lowercase());
    TOOLS
        .iter()
        .any(|tool| text.contains(tool) && !title.contains(tool))
}

/// The programs that may start `title`, the likeliest first. Tools and installers are only
/// given when there is nothing else.
pub fn likely_programs(title: &str, candidates: Vec<Candidate>) -> Vec<PathBuf> {
    let (tools, mut found): (Vec<_>, Vec<_>) = candidates
        .into_iter()
        .partition(|c| is_tool(&c.path, title));
    let title = letters(title);
    if found.is_empty() {
        found = tools;
    }
    found.sort_by_cached_key(|c| {
        let stem = c.path.file_stem().unwrap_or_default().to_string_lossy();
        let stem = letters(&stem);
        // The start is enough: archives often end with a version, programs with a system.
        let common = stem.bytes().zip(title.bytes()).take_while(|(a, b)| a == b);
        let alike = stem.len() > 2 && (title.contains(&stem) || common.count() >= 5);
        let start = matches!(stem.as_str(), "start" | "run" | "launch" | "play" | "game");
        (
            // A Linux version needs nothing else to run.
            is_windows(&c.path),
            !(alike || start),
            c.path.components().count(),
            Reverse(c.size),
            c.path.clone(),
        )
    });
    found.into_iter().map(|c| c.path).collect()
}

/// What runs Windows games when the user did not choose: the newest Proton, else Wine.
/// `found` lists the newest builds first.
pub fn windows_runner(found: &[DetectedRunner]) -> Option<DetectedRunner> {
    let of = |kind| found.iter().find(|r| r.kind == kind);
    of(RunnerKind::Proton)
        .or_else(|| of(RunnerKind::Wine))
        .cloned()
}

/// Makes `game`, whose files are in `folder`, start with `program` (path inside it). `runner`
/// runs Windows programs; the rest of the game's settings is kept.
pub fn start_with(game: &mut Game, folder: &Path, program: &Path, runner: Option<&DetectedRunner>) {
    let program = folder.join(program);
    let mut native = NativeGame::from_game(game);
    let text = |p: &Path| p.to_string_lossy().into_owned();
    native.command = text(&program);
    native.working_dir = program.parent().map(text);
    if !is_windows(&program) {
        native.runner = RunnerKind::Native;
        native.runner_path = None;
    } else if native.runner == RunnerKind::Native {
        native.runner = runner.map_or(RunnerKind::Wine, |r| r.kind);
        native.runner_path = runner.map(|r| text(&r.path));
    }
    native.apply_to(game);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceId;

    fn sorted(title: &str, files: &[(&str, u64)]) -> Vec<String> {
        let candidates = files
            .iter()
            .map(|(path, size)| Candidate {
                path: path.into(),
                size: *size,
            })
            .collect();
        likely_programs(title, candidates)
            .iter()
            .map(|p| p.display().to_string())
            .collect()
    }

    #[test]
    fn the_game_comes_before_its_tools() {
        assert_eq!(
            sorted(
                "Hollow Lantern v1.5",
                &[
                    ("unins000.exe", 900),
                    ("UnityCrashHandler64.exe", 1000),
                    ("_Redist/vcredist_x64.exe", 9000),
                    (
                        "HollowLantern/Binaries/Win64/HollowLantern-Win64-Shipping.exe",
                        9000
                    ),
                    ("editor.exe", 5000),
                    ("HollowLantern.exe", 10),
                ]
            ),
            [
                "HollowLantern.exe",
                "HollowLantern/Binaries/Win64/HollowLantern-Win64-Shipping.exe",
                "editor.exe"
            ]
        );
    }

    #[test]
    fn linux_programs_first_and_tools_when_alone() {
        assert_eq!(
            sorted(
                "Alba",
                &[("Alba.exe", 5), ("start.sh", 1), ("bin/x86_64", 9)]
            ),
            ["start.sh", "bin/x86_64", "Alba.exe"]
        );
        assert_eq!(sorted("Alba", &[("setup.exe", 5)]), ["setup.exe"]);
        assert_eq!(
            sorted("Crash Bandicoot", &[("crash.exe", 5), ("setup.exe", 5)]),
            ["crash.exe"]
        );
    }

    #[test]
    fn starting_a_windows_game_sets_a_runner_once() {
        let mut game = Game::new(SourceId::NATIVE, "g", "G");
        let proton = DetectedRunner {
            kind: RunnerKind::Proton,
            name: "GE".into(),
            path: "/p/proton".into(),
        };
        let folder = Path::new("/games/g");
        start_with(&mut game, folder, Path::new("bin/g.exe"), Some(&proton));
        let native = NativeGame::from_game(&game);
        assert_eq!(native.command, "/games/g/bin/g.exe");
        assert_eq!(native.working_dir.as_deref(), Some("/games/g/bin"));
        assert_eq!(native.runner_path.as_deref(), Some("/p/proton"));
        start_with(&mut game, folder, Path::new("other.exe"), None);
        let native = NativeGame::from_game(&game);
        assert_eq!(native.runner, RunnerKind::Proton, "the user's one is kept");
        start_with(&mut game, folder, Path::new("run.sh"), Some(&proton));
        assert_eq!(NativeGame::from_game(&game).runner, RunnerKind::Native);
    }
}
