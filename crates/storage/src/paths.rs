//! XDG directories of lico (`Paths`): config, data and cache roots plus the files inside them.
//! Resolution follows the XDG Base Directory spec; tests use `Paths::under` or a fake env lookup.
//! Must not create directories nor read files: callers do the I/O.

use std::path::{Path, PathBuf};

use crate::error::{StorageError, StorageResult};

/// Name of lico's sub-directory in each XDG root.
const APP_DIR: &str = "lico";

/// Resolved lico directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// `~/.config/lico`: hand-editable config.
    pub config: PathBuf,
    /// `~/.local/share/lico`: database and user data.
    pub data: PathBuf,
    /// `~/.cache/lico`: disposable files (artwork cache...).
    pub cache: PathBuf,
    /// User home, used to expand `~` in config paths.
    pub home: Option<PathBuf>,
}

impl Paths {
    /// Resolves the directories from the process environment.
    pub fn from_env() -> StorageResult<Self> {
        Self::resolve(|name| std::env::var(name).ok())
    }

    /// Resolves the directories with `lookup` as environment (injectable for tests).
    /// Per the XDG spec, relative or empty `$XDG_*_HOME` values are ignored.
    pub fn resolve(lookup: impl Fn(&str) -> Option<String>) -> StorageResult<Self> {
        let home = lookup("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
        let root = |var: &str, fallback: &str| -> StorageResult<PathBuf> {
            match lookup(var).map(PathBuf::from).filter(|p| p.is_absolute()) {
                Some(dir) => Ok(dir),
                None => home
                    .as_ref()
                    .map(|h| h.join(fallback))
                    .ok_or(StorageError::NoHome),
            }
        };
        Ok(Self {
            config: root("XDG_CONFIG_HOME", ".config")?.join(APP_DIR),
            data: root("XDG_DATA_HOME", ".local/share")?.join(APP_DIR),
            cache: root("XDG_CACHE_HOME", ".cache")?.join(APP_DIR),
            home,
        })
    }

    /// All directories under one root (`<root>/config`, `data`, `cache`, home `<root>/home`), for tests.
    pub fn under(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
            home: Some(root.join("home")),
        }
    }

    /// Expands a leading `~` of a path written in config.
    pub fn expand(&self, path: &str) -> PathBuf {
        expand_home(path, self.home.as_deref())
    }

    /// Emulator profiles folder: `[emulators] profiles_dir` if set, else `<config>/emulators`.
    pub fn profiles_dir(&self, emulators: &crate::config::Emulators) -> PathBuf {
        match &emulators.profiles_dir {
            Some(dir) => self.expand(dir),
            None => self.emulators_dir(),
        }
    }

    /// Main config file.
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// Default directory of emulator profiles (one TOML file per emulator).
    pub fn emulators_dir(&self) -> PathBuf {
        self.config.join("emulators")
    }

    /// SQLite database file.
    pub fn database_file(&self) -> PathBuf {
        self.data.join("lico.db")
    }
}

/// Expands a leading `~` or `~/` to `home`; other paths are returned unchanged.
pub fn expand_home(path: &str, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn falls_back_to_home() {
        let p = Paths::resolve(env(&[("HOME", "/home/u")])).unwrap();
        assert_eq!(p.config, PathBuf::from("/home/u/.config/lico"));
        assert_eq!(p.data, PathBuf::from("/home/u/.local/share/lico"));
        assert_eq!(p.cache, PathBuf::from("/home/u/.cache/lico"));
        assert_eq!(
            p.config_file(),
            PathBuf::from("/home/u/.config/lico/config.toml")
        );
    }

    #[test]
    fn xdg_variables_win_when_absolute() {
        let p = Paths::resolve(env(&[
            ("HOME", "/home/u"),
            ("XDG_CONFIG_HOME", "/cfg"),
            ("XDG_DATA_HOME", "relative/data"),
            ("XDG_CACHE_HOME", ""),
        ]))
        .unwrap();
        assert_eq!(p.config, PathBuf::from("/cfg/lico"));
        assert_eq!(p.data, PathBuf::from("/home/u/.local/share/lico"));
        assert_eq!(p.cache, PathBuf::from("/home/u/.cache/lico"));
    }

    #[test]
    fn missing_home_is_an_error_only_when_needed() {
        assert!(matches!(
            Paths::resolve(env(&[])),
            Err(StorageError::NoHome)
        ));
        let all = env(&[
            ("XDG_CONFIG_HOME", "/c"),
            ("XDG_DATA_HOME", "/d"),
            ("XDG_CACHE_HOME", "/k"),
        ]);
        assert!(Paths::resolve(all).is_ok());
    }

    #[test]
    fn under_root_and_files() {
        let p = Paths::under(Path::new("/tmp/t"));
        assert_eq!(p.emulators_dir(), PathBuf::from("/tmp/t/config/emulators"));
        assert_eq!(p.database_file(), PathBuf::from("/tmp/t/data/lico.db"));
        assert_eq!(p.expand("~/r"), PathBuf::from("/tmp/t/home/r"));
    }

    #[test]
    fn profiles_dir_override() {
        let p = Paths::under(Path::new("/t"));
        let mut emus = crate::config::Emulators::default();
        assert_eq!(p.profiles_dir(&emus), PathBuf::from("/t/config/emulators"));
        emus.profiles_dir = Some("~/emus".into());
        assert_eq!(p.profiles_dir(&emus), PathBuf::from("/t/home/emus"));
    }

    #[test]
    fn expands_tilde() {
        let home = Some(Path::new("/home/u"));
        assert_eq!(expand_home("~", home), PathBuf::from("/home/u"));
        assert_eq!(expand_home("~/Roms", home), PathBuf::from("/home/u/Roms"));
        assert_eq!(expand_home("~bob/x", home), PathBuf::from("~bob/x"));
        assert_eq!(expand_home("/abs", home), PathBuf::from("/abs"));
        assert_eq!(expand_home("~/x", None), PathBuf::from("~/x"));
    }
}
