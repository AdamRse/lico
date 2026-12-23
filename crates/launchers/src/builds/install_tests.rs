//! Tests of the installation of a build from small archives, good and malicious ones.

use std::path::PathBuf;

use flate2::Compression;
use flate2::write::GzEncoder;
use tar::{Builder, EntryType, Header};

use super::*;

const NAME: &str = "GE-Proton11-19";

type Archive = Builder<GzEncoder<File>>;

struct Setup {
    _tmp: tempfile::TempDir,
    store: BuildStore,
    archive: PathBuf,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    Setup {
        store: BuildStore::open(tmp.path().join("proton")),
        archive: tmp.path().join("a.tar.gz"),
        _tmp: tmp,
    }
}

fn add(tar: &mut Archive, path: &str, kind: EntryType, content: &str) {
    let mut header = Header::new_gnu();
    header.set_entry_type(kind);
    header.set_mode(0o755);
    // Written as is: `set_path` refuses the malicious names tested here.
    header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
    if kind == EntryType::Regular {
        header.set_size(content.len() as u64);
        header.set_cksum();
        tar.append(&header, content.as_bytes()).unwrap();
    } else {
        header.as_old_mut().linkname[..content.len()].copy_from_slice(content.as_bytes());
        header.set_size(0);
        header.set_cksum();
        tar.append(&header, io::empty()).unwrap();
    }
}

impl Setup {
    /// Writes the archive of a build with more entries, and installs it.
    fn install(&self, name: &str, more: &[(&str, EntryType, &str)]) -> Result<(), Failure> {
        let file = File::create(&self.archive).unwrap();
        let mut tar = Builder::new(GzEncoder::new(file, Compression::fast()));
        let top = format!("{name}-x86_64");
        add(&mut tar, &format!("{top}/proton"), EntryType::Regular, "#!");
        let version = format!("1797275376 {name}\n");
        add(
            &mut tar,
            &format!("{top}/version"),
            EntryType::Regular,
            &version,
        );
        for (path, kind, content) in more {
            add(&mut tar, path, *kind, content);
        }
        tar.into_inner().unwrap().finish().unwrap();
        let sum = sha512(&self.archive, &Stop::default()).unwrap();
        let sums = format!("{}  a.tar.gz\n", sum.to_uppercase());
        install(&self.store, NAME, &self.archive, &sums, &Stop::default())
    }

    fn left(&self) -> usize {
        fs::read_dir(&self.store.dir).map_or(0, Iterator::count)
    }
}

#[test]
fn installs_a_whole_build() {
    let s = setup();
    let link = "GE-Proton11-19-x86_64/files/pfx/a.dll";
    s.install(NAME, &[(link, EntryType::Symlink, "../../proton")])
        .unwrap();
    assert_eq!(s.store.installed(), [NAME]);
    let folder = s.store.folder(NAME);
    assert_eq!(
        fs::read_to_string(folder.join("files/pfx/a.dll")).unwrap(),
        "#!"
    );
    assert_eq!(s.left(), 1, "no temporary folder left");
    // Again, over a damaged one.
    fs::write(folder.join("extra"), "").unwrap();
    s.install(NAME, &[]).unwrap();
    assert!(!folder.join("extra").exists());
}

#[test]
fn refuses_wrong_or_malicious_archives() {
    let s = setup();
    let top = "GE-Proton11-19-x86_64";
    let (path, link) = (format!("{top}/../../../evil"), format!("{top}/l"));
    let deep = format!("{top}/a/l");
    for more in [
        (path.as_str(), EntryType::Regular, "x"),
        ("/tmp/lico-evil", EntryType::Regular, "x"),
        (link.as_str(), EntryType::Symlink, "/etc/passwd"),
        (link.as_str(), EntryType::Symlink, "../../outside"),
        (deep.as_str(), EntryType::Link, "../outside"),
        ("second/file", EntryType::Regular, "x"),
    ] {
        assert!(
            matches!(s.install(NAME, &[more]), Err(Failure::Failed(_))),
            "{more:?}"
        );
        assert_eq!(s.left(), 0, "{more:?}");
    }
    // Another build than the one announced.
    assert!(s.install("GE-Proton9-1", &[]).is_err());
    assert!(s.store.installed().is_empty());
}

#[test]
fn a_corrupted_download_is_thrown_away() {
    let s = setup();
    fs::write(&s.archive, "half").unwrap();
    let failed = install(&s.store, NAME, &s.archive, "00ff  a", &Stop::default());
    assert!(matches!(failed, Err(Failure::Failed(why)) if why.contains("checksum")));
    assert!(!s.archive.exists());
}

#[test]
fn stops_at_once_and_cleans_leftovers() {
    let s = setup();
    fs::write(&s.archive, "x").unwrap();
    let stop = Stop::default();
    stop.set_game(true);
    assert_eq!(
        install(&s.store, NAME, &s.archive, "", &stop),
        Err(Failure::Stopped)
    );
    assert!(s.archive.exists(), "kept for later");

    let downloads = s.store.dir.join(DOWNLOADS);
    fs::create_dir_all(&downloads).unwrap();
    fs::create_dir_all(s.store.dir.join(".new-GE-Proton11-17/x")).unwrap();
    for name in [NAME, "GE-Proton11-17"] {
        fs::write(downloads.join(archive_name(name)), "").unwrap();
    }
    clean(&s.store, &[NAME.to_owned()]);
    assert!(downloads.join(archive_name(NAME)).exists());
    assert_eq!(fs::read_dir(&downloads).unwrap().count(), 1);
    assert_eq!(s.left(), 1);
}
