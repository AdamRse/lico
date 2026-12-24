//! Archives of games (`zip`, `7z`, `tar` and its compressed forms): recognised by name, unpacked
//! by the first program found on this PC (`tar`, `7z`, `bsdtar`, `unzip`), then checked: no link
//! may lead out of the folder. Also `merge`, which puts unpacked files over an older version
//! without replacing newer ones (saves and settings kept in the game's folder).

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use lico_core::model::{Age, age};
use lico_core::services::{RemoteError, RemoteProblem, RemoteResult};

use crate::explain;
use crate::local::local_err;
use crate::runner::CommandRunner;

/// Suffixes of the archives lico can install; `true` = for `tar`.
const KINDS: [(&str, bool); 12] = [
    (".tar.gz", true),
    (".tar.xz", true),
    (".tar.zst", true),
    (".tar.bz2", true),
    (".tar", true),
    (".tgz", true),
    (".txz", true),
    (".tzst", true),
    (".tbz2", true),
    (".zip", false),
    (".7z", false),
    (".zipx", false),
];

/// Name without its archive suffix, and whether `tar` reads it; `None` = not an archive.
fn split(name: &str) -> Option<(&str, bool)> {
    let lower = name.to_ascii_lowercase();
    KINDS.iter().find_map(|(suffix, tar)| {
        let stem = lower.strip_suffix(suffix)?;
        (!stem.is_empty()).then(|| (&name[..stem.len()], *tar))
    })
}

/// The title of a game from its archive's name (`Hollow_Lantern-v1.5.7z` → `Hollow Lantern
/// v1.5`); `None` = not an archive.
pub fn title(name: &str) -> Option<String> {
    let (stem, _) = split(name)?;
    // Dots separate words only in names without spaces, and not inside `1.5`.
    let chars: Vec<char> = stem.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let text: String = chars
        .iter()
        .enumerate()
        .map(|(i, c)| match c {
            '_' => ' ',
            '-' if !stem.contains(' ') => ' ',
            '.' if !stem.contains(' ') && !(i > 0 && digit(i - 1) && digit(i + 1)) => ' ',
            c => *c,
        })
        .collect();
    let words: Vec<&str> = text.split_whitespace().collect();
    Some(words.join(" ")).filter(|t| !t.is_empty())
}

/// Commands able to unpack `archive` into `dir`, best first.
fn commands(archive: &Path, dir: &Path) -> Vec<(&'static str, Vec<String>)> {
    let file = archive.to_string_lossy().into_owned();
    let to = dir.to_string_lossy().into_owned();
    let tar = vec!["-xf".into(), file.clone(), "-C".into(), to.clone()];
    let name = archive.file_name().unwrap_or_default().to_string_lossy();
    if split(&name).is_some_and(|(_, tar)| tar) {
        return vec![("tar", tar.clone()), ("bsdtar", tar)];
    }
    let seven: Vec<String> = vec![
        "x".into(),
        "-y".into(),
        "-bd".into(),
        format!("-o{to}"),
        file.clone(),
    ];
    let mut all: Vec<_> = ["7z", "7zz", "7za"]
        .into_iter()
        .map(|program| (program, seven.clone()))
        .collect();
    all.push(("bsdtar", tar));
    if name.to_ascii_lowercase().ends_with(".zip") {
        all.push((
            "unzip",
            vec!["-q".into(), "-o".into(), file, "-d".into(), to],
        ));
    }
    all
}

/// Unpacks `archive` into the new folder `dir`; gives the folder of the files (the only folder
/// of the archive, when it holds just one). On failure, `dir` is removed.
pub fn unpack(runner: &dyn CommandRunner, archive: &Path, dir: &Path) -> RemoteResult<PathBuf> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).map_err(|e| local_err(dir, &e))?;
    let done = run_first(runner, archive, dir).and_then(|()| checked_content(dir));
    if done.is_err() {
        let _ = fs::remove_dir_all(dir);
    }
    done
}

/// Checks the files unpacked in `dir`, and gives their folder.
pub fn checked_content(dir: &Path) -> RemoteResult<PathBuf> {
    check_links(dir, dir).map_err(|e| local_err(dir, &e))?;
    content(dir).map_err(|e| local_err(dir, &e))
}

/// The command unpacking `archive` into `dir`, with the first program this PC has.
pub fn command(
    runner: &dyn CommandRunner,
    archive: &Path,
    dir: &Path,
) -> RemoteResult<(String, Vec<String>)> {
    commands(archive, dir)
        .into_iter()
        .find(|(program, _)| runner.run(program, &["--help".into()], &mut |_| {}).is_ok())
        .map(|(program, args)| (program.to_owned(), args))
        .ok_or_else(no_program)
}

/// Checks a program of this PC can unpack an archive of this name.
pub fn check_program(runner: &dyn CommandRunner, name: &str) -> RemoteResult<()> {
    command(runner, Path::new(name), Path::new("")).map(|_| ())
}

fn no_program() -> RemoteError {
    RemoteError::new(RemoteProblem::NoUnpacker, "7zip")
}

fn run_first(runner: &dyn CommandRunner, archive: &Path, dir: &Path) -> RemoteResult<()> {
    for (program, args) in commands(archive, dir) {
        let out = match runner.run(program, &args, &mut |_| {}) {
            Ok(out) => out,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(RemoteError::new(
                    RemoteProblem::NoUnpacker,
                    format!("{program}: {e}"),
                ));
            }
        };
        if out.success() {
            return Ok(());
        }
        let errors = if out.stderr.trim().is_empty() {
            &out.stdout
        } else {
            &out.stderr
        };
        let problem = match explain::problem(out.code, errors) {
            RemoteProblem::NoSpace => RemoteProblem::NoSpace,
            _ => RemoteProblem::Failed,
        };
        let detail = format!("{program}: {}", explain::detail(errors));
        return Err(RemoteError::new(problem, detail));
    }
    Err(no_program())
}

/// Refuses links leading out of `root`: a game started later would write through them.
fn check_links(root: &Path, dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let kind = fs::symlink_metadata(&path)?.file_type();
        if kind.is_dir() {
            check_links(root, &path)?;
        } else if kind.is_symlink() {
            let target = fs::read_link(&path)?;
            let depth = dir.strip_prefix(root).map_or(0, |p| p.components().count());
            if leaves(depth, &target) {
                return Err(io::Error::other(format!(
                    "unsafe link in the archive: {}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

/// Whether a link `depth` folders deep leads out of the root.
fn leaves(depth: usize, target: &Path) -> bool {
    let mut depth = depth;
    for part in target.components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::CurDir => {}
            _ => return true,
        }
    }
    false
}

/// `dir`, or the folder it holds when there is nothing else.
fn content(dir: &Path) -> io::Result<PathBuf> {
    let entries: Vec<_> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
    Ok(match entries.as_slice() {
        [only] if only.file_type()?.is_dir() => only.path(),
        _ => dir.to_owned(),
    })
}

/// Moves the content of `from` into `to`, on the same disk. A file newer in `to` stays.
pub fn merge(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let old = fs::symlink_metadata(&target).ok();
        if entry.file_type()?.is_dir() {
            match old {
                Some(old) if old.is_dir() => merge(&source, &target)?,
                Some(_) => {
                    fs::remove_file(&target)?;
                    fs::rename(&source, &target)?;
                }
                None => fs::rename(&source, &target)?,
            }
            continue;
        }
        if let Some(old) = old.filter(fs::Metadata::is_file) {
            let new = fs::symlink_metadata(&source)?;
            let stamp = |m: &fs::Metadata| Ok::<_, io::Error>((m.len(), m.modified()?));
            if age(stamp(&new)?, stamp(&old)?) != Age::Newer {
                continue;
            }
        }
        fs::rename(&source, &target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::runner::{CommandOutput, SystemRunner};

    #[test]
    fn titles_from_names() {
        let t = |name: &str| title(name).unwrap_or_default();
        assert_eq!(t("Hollow_Lantern-v1.5.7z"), "Hollow Lantern v1.5");
        assert_eq!(
            t("Alba.A.Wildlife.Adventure.tar.gz"),
            "Alba A Wildlife Adventure"
        );
        assert_eq!(t("Half-Life 2 (2004).ZIP"), "Half-Life 2 (2004)");
        assert_eq!((title("notes.txt"), title(".zip")), (None, None));
    }

    #[test]
    fn links_may_not_leave_the_folder() {
        assert!(!leaves(1, Path::new("../lib/a.so")));
        assert!(leaves(1, Path::new("../../a")));
        assert!(leaves(3, Path::new("/etc/passwd")));
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("in/sub")).unwrap();
        std::os::unix::fs::symlink("../ok", tmp.path().join("in/sub/fine")).unwrap();
        let dir = tmp.path().join("in");
        assert!(check_links(&dir, &dir).is_ok());
        std::os::unix::fs::symlink("../../bad", dir.join("sub/bad")).unwrap();
        assert!(check_links(&dir, &dir).is_err());
    }

    #[test]
    fn merging_keeps_newer_files() {
        let tmp = tempfile::tempdir().unwrap();
        let (new, old) = (tmp.path().join("new"), tmp.path().join("old"));
        let write = |path: PathBuf, text: &str, age: u64| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            let time = SystemTime::now() - Duration::from_secs(age);
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(time).unwrap();
        };
        write(new.join("game.exe"), "v2", 100);
        write(new.join("data/save.dat"), "empty", 100);
        write(new.join("more/x"), "x", 100);
        write(old.join("game.exe"), "v1", 900);
        write(old.join("data/save.dat"), "mine", 10);
        write(old.join("data/mod"), "mod", 900);
        merge(&new, &old).unwrap();
        let read = |path: &str| fs::read_to_string(old.join(path)).unwrap();
        assert_eq!(read("game.exe"), "v2");
        assert_eq!(read("data/save.dat"), "mine");
        assert_eq!(
            (read("data/mod"), read("more/x")),
            ("mod".into(), "x".into())
        );
    }

    /// No program is installed.
    struct Bare;

    impl CommandRunner for Bare {
        fn run(&self, _: &str, _: &[String], _: &mut dyn FnMut(&str)) -> io::Result<CommandOutput> {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    #[test]
    fn unpacks_with_what_is_installed() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("src/Game/bin")).unwrap();
        fs::write(tmp.path().join("src/Game/bin/run"), "x").unwrap();
        let archive = tmp.path().join("g.tar.gz");
        let tar = std::process::Command::new("tar")
            .args(["-czf", &archive.to_string_lossy(), "-C"])
            .arg(tmp.path().join("src"))
            .arg("Game")
            .status();
        assert!(tar.unwrap().success());
        let dir = tmp.path().join("out");
        let runner = SystemRunner::default();
        let content = unpack(&runner, &archive, &dir).unwrap();
        assert_eq!(content, dir.join("Game"), "a single folder is skipped");
        let err = unpack(&Bare, &archive, &dir).unwrap_err();
        assert_eq!(err.problem, RemoteProblem::NoUnpacker);
        fs::write(&archive, "broken").unwrap();
        let err = unpack(&runner, &archive, &dir).unwrap_err();
        assert_eq!(err.problem, RemoteProblem::Failed);
        assert!(!dir.exists());
    }
}
