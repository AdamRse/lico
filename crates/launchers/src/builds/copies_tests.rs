//! Tests of the prefix copies on small fake prefixes.

use std::os::unix::fs::symlink;

use super::*;

const OLD: &str = "GE-Proton10-34";
const NEW: &str = "GE-Proton11-19";
const SAVE: &str = "pfx/drive_c/users/steamuser/Saved Games/s.dat";
const REGISTRY: &str = "pfx/system.reg";

struct Setup {
    tmp: tempfile::TempDir,
    prefix: PathBuf,
    copies: PrefixCopies,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let s = Setup {
        prefix: tmp.path().join("Prefixes/My Game"),
        copies: PrefixCopies {
            dir: tmp.path().join("data/prefix-copies"),
        },
        tmp,
    };
    s.write(REGISTRY, "old registry");
    s.write(SAVE, "level 1");
    s.write("version", OLD);
    symlink("/", s.prefix.join("pfx/z:")).unwrap();
    s
}

impl Setup {
    fn write(&self, rel: &str, content: &str) {
        let file = self.prefix.join(rel);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.prefix.join(rel)).unwrap()
    }

    fn copied(&self, rel: &str) -> String {
        let copy = self.copies.folder(&self.prefix).join("prefix");
        fs::read_to_string(copy.join(rel)).unwrap()
    }

    /// Copied, then changed by the new build, then played.
    fn upgraded(&self) {
        self.copies.make(&self.prefix, OLD, NEW, 1 << 20).unwrap();
        self.write(REGISTRY, "new registry");
        self.write(SAVE, "level 9");
    }

    fn nothing_left_behind(&self) {
        let names = |d: &Path| fs::read_dir(d).unwrap().count();
        assert_eq!(names(self.prefix.parent().unwrap()), 1);
        assert_eq!(names(&self.copies.dir), 1);
    }
}

#[test]
fn going_back_keeps_the_newest_saves_and_can_be_undone() {
    let s = setup();
    s.upgraded();
    let info = s.copies.info(&s.prefix).unwrap();
    assert_eq!((info.build.as_str(), info.before.as_str()), (OLD, NEW));

    let saves = [PathBuf::from(SAVE), "pfx/no such save".into()];
    s.copies.swap(&s.prefix, NEW, &saves).unwrap();
    assert_eq!(s.read(REGISTRY), "old registry");
    assert_eq!(s.read(SAVE), "level 9");
    assert_eq!(s.copied(REGISTRY), "new registry");
    assert_eq!(s.copies.info(&s.prefix).unwrap().build, NEW);
    s.nothing_left_behind();

    s.copies.swap(&s.prefix, OLD, &saves).unwrap();
    assert_eq!(s.read(REGISTRY), "new registry");
    s.nothing_left_behind();
}

#[test]
fn saves_behind_a_link_out_of_the_prefix_are_not_touched() {
    let s = setup();
    let cloud = s.tmp.path().join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    fs::write(cloud.join("c.dat"), "cloud save").unwrap();
    symlink(&cloud, s.prefix.join("pfx/linked")).unwrap();
    s.upgraded();
    let kept = [PathBuf::from("pfx/linked"), "pfx/linked/c.dat".into()];
    s.copies.swap(&s.prefix, NEW, &kept).unwrap();
    assert_eq!(
        fs::read_to_string(cloud.join("c.dat")).unwrap(),
        "cloud save"
    );
    assert!(s.prefix.join("pfx/linked").is_symlink());
}

#[test]
fn a_link_of_the_copy_does_not_send_saves_elsewhere() {
    let s = setup();
    let outside = s.tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("s.dat"), "not ours").unwrap();
    let folder = s.prefix.join("pfx/drive_c/users/steamuser/Saved Games");
    fs::remove_dir_all(&folder).unwrap();
    symlink(&outside, &folder).unwrap();
    s.copies.make(&s.prefix, OLD, NEW, 1 << 20).unwrap();
    fs::remove_file(&folder).unwrap();
    s.write(SAVE, "level 9");
    s.copies.swap(&s.prefix, NEW, &[SAVE.into()]).unwrap();
    assert_eq!(s.read(SAVE), "level 9");
    assert_eq!(
        fs::read_to_string(outside.join("s.dat")).unwrap(),
        "not ours"
    );
}

#[test]
fn too_big_a_prefix_is_not_copied() {
    let s = setup();
    let made = s.copies.make(&s.prefix, OLD, NEW, 5);
    assert!(matches!(made, Err(CopyError::TooBig(_))));
    assert!(s.copies.info(&s.prefix).is_none());
    assert!(s.copies.swap(&s.prefix, NEW, &[]).is_err());
    assert_eq!(s.read(REGISTRY), "old registry");
}

#[test]
fn repairs_an_exchange_cut_short() {
    // Between the two renames: the prefix has only its temporary name.
    let s = setup();
    s.upgraded();
    let old = tree::sibling(&s.prefix, "old");
    fs::rename(&s.prefix, &old).unwrap();
    s.copies.clean();
    assert_eq!(s.read(SAVE), "level 9");
    // Before the replaced prefix became the copy.
    tree::copy_tree(&s.prefix, &old).unwrap();
    fs::write(old.join(REGISTRY), "replaced").unwrap();
    s.copies.recover(&s.prefix).unwrap();
    assert_eq!(s.copied(REGISTRY), "replaced");
    s.nothing_left_behind();
}

#[test]
fn copies_go_with_their_game_but_not_with_an_unplugged_disk() {
    let s = setup();
    s.upgraded();
    fs::create_dir_all(s.copies.dir.join("x-1234-new")).unwrap();
    let disk = s.prefix.parent().unwrap().to_owned();
    let away = s.tmp.path().join("away");
    fs::rename(&disk, &away).unwrap();
    s.copies.clean();
    assert_eq!(fs::read_dir(&s.copies.dir).unwrap().count(), 1);
    fs::rename(&away, &disk).unwrap();
    tree::remove(&s.prefix).unwrap();
    s.copies.clean();
    assert_eq!(fs::read_dir(&s.copies.dir).unwrap().count(), 0);
}

#[test]
fn names_the_build_that_last_ran() {
    let s = setup();
    assert_eq!(last_build(&s.prefix).as_deref(), Some(OLD));
    // GE-Proton 11 writes the same prefix version for every build.
    s.write("version", "11.0-100\n");
    let builds = s.tmp.path().join("proton");
    let config = |folder: &str| {
        let files = builds.join(folder).join("files/share/fonts/");
        s.write("config_info", &format!("11.0-100\n{}\nx", files.display()));
    };
    config(NEW);
    assert_eq!(last_build(&s.prefix).as_deref(), Some(NEW));
    config("GE-Proton-latest");
    assert_eq!(last_build(&s.prefix).as_deref(), Some("11.0-100"));
    super::super::store::fake_build(&builds.join("GE-Proton-latest"), "GE-Proton11-17");
    assert_eq!(last_build(&s.prefix).as_deref(), Some("GE-Proton11-17"));
    s.write("version", "");
    assert_eq!(last_build(&s.prefix), None);
    assert_eq!(last_build(Path::new("/nonexistent")), None);
}
