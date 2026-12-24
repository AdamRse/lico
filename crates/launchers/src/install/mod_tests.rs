//! Tests of whole installations with fake installers: what is run, what is added to the library,
//! and what is left on the disk after a failure or a cancellation.

use std::fs;
use std::time::{Duration, Instant};

use super::testing::{Behaviour, FakeArchives, FakeSaves, FakeSetup, Rule, program};
use super::*;
use lico_core::model::native::attr;
use lico_core::model::{DetectedRunner, Game, GameId, RunnerKind, SourceId};
use lico_core::testing::MemoryRepos;

pub(super) struct Bench {
    pub tmp: tempfile::TempDir,
    pub setup: Arc<FakeSetup>,
    pub games: Arc<MemoryRepos>,
    pub saves: Arc<FakeSaves>,
    pub installer: GameInstaller,
}

pub(super) fn bench(rules: Vec<Rule>) -> Bench {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_owned();
    let downloads = root.join("downloads");
    fs::create_dir_all(&downloads).unwrap();
    for (file, title) in [
        ("setup_quest_1.0_(7).exe", "Quest"),
        ("setup_quest_dlc_one_1.0_(7).exe", "Quest: One"),
        ("setup_quest_dlc_two_1.0_(7).exe", "Quest: Two"),
    ] {
        fs::write(downloads.join(file), program(title)).unwrap();
    }
    let setup = Arc::new(FakeSetup {
        rules,
        ..FakeSetup::default()
    });
    let games = Arc::new(MemoryRepos::default());
    let games_dir = root.join("games");
    let saves = Arc::new(FakeSaves::default());
    let installer = GameInstaller::new(InstallerParts {
        runner: setup.clone(),
        games: games.clone(),
        archives: Arc::new(FakeArchives(games.clone())),
        prefixes: root.join("prefixes"),
        steam_root: None,
        saves: Some(saves.clone()),
        home: Some(root.join("home")),
        logs: root.join("logs"),
        games_dir: Box::new(move || games_dir.clone()),
    });
    Bench {
        tmp,
        setup,
        games,
        saves,
        installer,
    }
}

impl Bench {
    pub fn request(&self) -> InstallRequest {
        let found = self
            .installer
            .find(&self.tmp.path().join("downloads"))
            .unwrap();
        let package = found.packages.into_iter().next().unwrap();
        InstallRequest {
            kind: package.kind,
            title: package.title,
            installer: package.installer,
            addons: package.addons,
            dir: package.dir,
            runner: DetectedRunner {
                kind: RunnerKind::Proton,
                name: "Proton".into(),
                path: "/p/proton".into(),
            },
            replaces: None,
        }
    }

    /// Runs `request` to its end.
    pub fn install(&self, request: InstallRequest) -> InstallState {
        self.installer.start(request);
        self.wait(|s| !matches!(s, InstallState::Running { .. }))
    }

    pub fn wait(&self, wanted: impl Fn(&InstallState) -> bool) -> InstallState {
        let end = Instant::now() + Duration::from_secs(20);
        while !wanted(&self.installer.state()) {
            assert!(Instant::now() < end, "stuck: {:?}", self.installer.state());
            std::thread::sleep(Duration::from_millis(5));
        }
        self.installer.state()
    }

    pub fn game(&self, id: &str) -> Option<Game> {
        let id = GameId::new(&SourceId::NATIVE, id);
        self.games.game(&id).unwrap()
    }

    /// Nothing installed is left.
    fn assert_clean(&self) {
        assert!(!self.tmp.path().join("games/Quest").exists());
        assert!(!self.tmp.path().join("prefixes/quest").exists());
        assert!(self.games.games().unwrap().is_empty());
    }
}

#[test]
fn installs_the_game_with_its_addons() {
    let b = bench(Vec::new());
    let heard = Arc::new(Mutex::new(0));
    let count = heard.clone();
    b.installer
        .listen(Box::new(move || *count.lock().unwrap() += 1));
    let state = b.install(b.request());
    let done = InstallState::Done {
        game: GameId::new(&SourceId::NATIVE, "quest"),
        title: "Quest".into(),
        failed: Vec::new(),
        programs: None,
    };
    assert_eq!(state, done);
    assert!(*heard.lock().unwrap() >= 4, "each step, then the end");

    let dir = b.tmp.path().join("games/Quest");
    let game = b.game("quest").unwrap();
    let native = lico_core::model::NativeGame::from_game(&game);
    assert_eq!(native.command, dir.join("bin/game.exe").to_string_lossy());
    assert_eq!(native.args, "-x");
    assert_eq!(native.runner, RunnerKind::Proton);
    assert_eq!(native.runner_path.as_deref(), Some("/p/proton"));
    assert_eq!(game.attribute(attr::GOG_ID), Some("9"));
    assert_eq!(game.install_dir, Some(dir.clone()));
    assert!(!dir.join(".lico-installing").exists());

    let specs = b.setup.specs.lock().unwrap();
    assert_eq!(specs.len(), 3);
    assert_eq!(specs[0].program, "/p/proton");
    assert!(specs[0].args[1].ends_with("setup_quest_1.0_(7).exe"));
    assert!(specs[0].args.contains(&"/VERYSILENT".to_owned()));
    // The prefix the launcher will use.
    let prefix = b.tmp.path().join("prefixes/quest");
    assert_eq!(
        specs[2].env["STEAM_COMPAT_DATA_PATH"],
        prefix.to_string_lossy()
    );
}

#[test]
fn a_failed_addon_does_not_lose_the_game() {
    let b = bench(vec![("dlc_one", Behaviour::Fails(2))]);
    let state = b.install(b.request());
    let done = InstallState::Done {
        game: GameId::new(&SourceId::NATIVE, "quest"),
        title: "Quest".into(),
        failed: vec!["Quest: One".into()],
        programs: None,
    };
    assert_eq!(state, done);
    assert_eq!(b.setup.count(), 3);
    assert!(b.game("quest").is_some());
}

#[test]
fn a_failure_leaves_nothing() {
    let b = bench(vec![("quest_1.0", Behaviour::Fails(4))]);
    let problem = InstallProblem::Failed("Disk error. (code 4)".into());
    assert_eq!(b.install(b.request()), InstallState::Failed(problem));
    b.assert_clean();
}

#[test]
fn an_installer_waiting_for_a_file_is_stopped() {
    let b = bench(vec![("quest_1.0", Behaviour::Asks("setup_quest-4.bin"))]);
    let problem = InstallProblem::MissingPart("setup_quest-4.bin".into());
    assert_eq!(b.install(b.request()), InstallState::Failed(problem));
    b.assert_clean();
}

#[test]
fn cancelling_or_closing_lico_removes_the_files() {
    let b = bench(vec![("dlc_two", Behaviour::Hangs)]);
    b.installer.start(b.request());
    b.wait(|s| matches!(s, InstallState::Running { step: 3, .. }));
    // Another one is refused meanwhile.
    b.installer.start(b.request());
    b.installer.cancel();
    assert_eq!(
        b.wait(|s| !matches!(s, InstallState::Running { .. })),
        InstallState::Cancelled
    );
    b.assert_clean();

    b.installer.start(b.request());
    b.wait(|s| matches!(s, InstallState::Running { step: 3, .. }));
    b.installer.stop();
    assert_eq!(b.installer.state(), InstallState::Cancelled);
    b.assert_clean();
}

#[test]
fn an_addon_alone_is_refused() {
    let b = bench(Vec::new());
    let mut request = b.request();
    request.installer = request.addons.remove(0).installer;
    let state = b.install(request);
    assert_eq!(state, InstallState::Failed(InstallProblem::AddonOnly));
    b.assert_clean();
}

#[test]
fn files_without_information_are_kept() {
    let b = bench(vec![("quest", Behaviour::NoInfo)]);
    let dir = b.request().dir;
    let state = b.install(b.request());
    let problem = InstallProblem::NoExecutable(dir.clone());
    assert_eq!(state, InstallState::Failed(problem));
    assert!(dir.join("data.pak").exists());
    assert!(!dir.join(".lico-installing").exists());
}

#[test]
fn never_writes_in_a_folder_holding_something_else() {
    let b = bench(Vec::new());
    let dir = b.request().dir;
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("photo.jpg"), "mine").unwrap();
    assert!(
        b.request().dir.ends_with("Quest (2)"),
        "another one is offered"
    );
    let in_use = InstallState::Failed(InstallProblem::FolderInUse);
    let mut request = b.request();
    request.dir = dir.clone();
    assert_eq!(b.install(request), in_use);
    assert!(dir.join("photo.jpg").exists());
    assert_eq!(b.setup.count(), 0);
    // Left by a crash of lico: used again.
    fs::write(dir.join(".lico-installing"), "").unwrap();
    assert!(matches!(b.install(b.request()), InstallState::Done { .. }));
    assert!(!dir.join("photo.jpg").exists());

    for bad in ["relative", "/", "/games/../etc", "/games/a:b"] {
        let mut request = b.request();
        request.dir = bad.into();
        let state = b.install(request);
        assert!(
            matches!(state, InstallState::Failed(InstallProblem::BadFolder(_))),
            "{bad}"
        );
    }
}

#[test]
fn installing_again_updates_the_game_and_keeps_its_settings() {
    let b = bench(vec![("dlc_two", Behaviour::Hangs)]);
    let mut request = b.request();
    let addons = std::mem::take(&mut request.addons);
    b.install(request.clone());
    let mut game = b.game("quest").unwrap();
    game.title = "My quest".into();
    game.attributes.insert(attr::ARGS.into(), "-mine".into());
    b.games.upsert_game(&game).unwrap();

    // Cancelled: the game stays.
    request.addons = addons;
    b.installer.start(request.clone());
    b.wait(|s| matches!(s, InstallState::Running { step: 3, .. }));
    b.installer.cancel();
    b.wait(|s| *s == InstallState::Cancelled);
    assert!(request.dir.join("bin/game.exe").exists());

    request.addons.pop();
    let done = InstallState::Done {
        game: GameId::new(&SourceId::NATIVE, "quest"),
        title: "My quest".into(),
        failed: Vec::new(),
        programs: None,
    };
    assert_eq!(b.install(request), done);
    assert_eq!(b.games.games().unwrap().len(), 1);
    let game = b.game("quest").unwrap();
    assert_eq!(game.attribute(attr::ARGS), Some("-mine"));
}

impl Bench {
    /// A request for the archive `name`.
    pub fn archive(&self, name: &str) -> InstallRequest {
        let file = self.tmp.path().join("downloads").join(name);
        fs::write(&file, "zip").unwrap();
        let package = self.installer.find(&file).unwrap().packages.remove(0);
        InstallRequest {
            kind: package.kind,
            title: package.title,
            installer: package.installer,
            addons: Vec::new(),
            dir: package.dir,
            ..self.request()
        }
    }

    /// Names in the folder of games.
    pub fn installed(&self) -> Vec<String> {
        let entries = fs::read_dir(self.tmp.path().join("games")).unwrap();
        let names = entries.flatten().map(|e| e.file_name().into_string());
        names.map(Result::unwrap).collect()
    }
}

#[test]
fn installs_an_archive_then_updates_it_in_place() {
    let b = bench(Vec::new());
    let InstallState::Done {
        title, programs, ..
    } = b.install(b.archive("alba.zip"))
    else {
        panic!("{:?}", b.installer.state());
    };
    assert_eq!((title.as_str(), programs.unwrap().chosen), ("alba", 0));
    assert_eq!(b.installed(), ["alba"], "nothing else is left");
    assert!(b.game("alba").is_some());
    let again = b.archive("alba.zip");
    assert!(matches!(b.install(again), InstallState::Done { .. }));
    // Something of the user's.
    let mut other = b.archive("other.zip");
    other.dir = b.tmp.path().join("downloads");
    assert_eq!(
        b.install(other),
        InstallState::Failed(InstallProblem::FolderInUse)
    );
}

#[test]
fn an_archive_holding_an_installer_runs_it() {
    let b = bench(Vec::new());
    let state = b.install(b.archive("gog.zip"));
    assert!(matches!(state, InstallState::Done { programs: None, .. }));
    assert_eq!(b.installed(), ["gog"]);
    let dir = b.tmp.path().join("games/gog");
    assert!(dir.join("bin/game.exe").is_file());
    assert_eq!(b.game("gog").unwrap().attribute(attr::GOG_ID), Some("9"));
}

#[test]
fn a_bad_or_cancelled_archive_leaves_nothing() {
    let b = bench(Vec::new());
    let state = b.install(b.archive("broken.zip"));
    let problem = InstallProblem::BadArchive("unpack (code 2)".into());
    assert_eq!(state, InstallState::Failed(problem));
    assert!(b.installed().is_empty());
    b.installer.start(b.archive("slow.zip"));
    b.wait(|_| b.setup.count() == 2);
    b.installer.cancel();
    b.wait(|s| *s == InstallState::Cancelled);
    assert!(b.installed().is_empty());

    let state = b.install(b.archive("empty.zip"));
    let kept = b.tmp.path().join("games/empty");
    let problem = InstallProblem::NoExecutable(kept);
    assert_eq!(state, InstallState::Failed(problem));
    assert_eq!(b.installed(), ["empty"]);
    assert!(b.games.games().unwrap().is_empty());
}
