//! Tests of `DesktopSetup` on a fake PC (`Pc`): three monitors, a TV that is off, one graphics
//! card with one HDMI sound output at a time, speakers. Commands change it like the real tools.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;

const TV_SINK: &str = "alsa_output.gpu.tv";
const SPEAKERS: &str = "alsa_output.pch.analog";

/// Mode id, width, rate.
type Mode = (&'static str, u32, f64);
/// Connector, model, modes.
const PLUGS: [(&str, &str, &[Mode]); 3] = [
    ("DP-2", "DELL", &[("41", 1920, 60.0)]),
    ("DP-3", "LG TV", &[("19", 4096, 24.0), ("23", 1920, 60.0)]),
    (
        "HDMI-A-3",
        "LG WIDE",
        &[("59", 2560, 59.98), ("60", 2560, 74.99)],
    ),
];

#[derive(Debug, Clone, PartialEq)]
struct Pc {
    /// Connector → on, mode, x, priority.
    screens: BTreeMap<String, (bool, String, i32, u32)>,
    profile: String,
    default_sink: String,
    volumes: BTreeMap<String, (bool, u32)>,
    /// The TV shows a picture: lost when the main screen goes off with or after it.
    picture: bool,
    /// Screen changes are accepted but not done.
    stuck: bool,
}

impl Pc {
    fn new() -> Self {
        let on = |on, mode: &str, x, priority| (on, mode.to_owned(), x, priority);
        Self {
            screens: [
                ("DP-2".into(), on(true, "41", 0, 2)),
                ("DP-3".into(), on(false, "23", 0, 1)),
                ("HDMI-A-3".into(), on(true, "60", 1920, 1)),
            ]
            .into(),
            profile: "wide".into(),
            default_sink: SPEAKERS.into(),
            volumes: [
                (SPEAKERS.into(), (true, 30_000)),
                (TV_SINK.into(), (true, 10)),
            ]
            .into(),
            picture: false,
            stuck: false,
        }
    }

    fn screens_json(&self) -> Value {
        let outputs: Vec<Value> = PLUGS
            .iter()
            .filter_map(|(name, _, modes)| {
                let (on, mode, x, priority) = self.screens.get(*name)?;
                let modes: Vec<Value> = modes
                    .iter()
                    .map(|(id, w, hz)| {
                        json!({"id": id, "refreshRate": hz, "size": {"width": w, "height": 1080}})
                    })
                    .collect();
                Some(
                    json!({"name": name, "connected": true, "enabled": on, "priority": priority,
                    "currentModeId": mode, "modes": modes, "pos": {"x": x, "y": 0},
                    "scale": 1, "rotation": 1}),
                )
            })
            .collect();
        json!({ "outputs": outputs })
    }

    fn cards_json(&self) -> Value {
        let tv = self.screens["DP-3"].0;
        let port = |on: bool, model: &str, profile: &str| {
            let availability = if on { "available" } else { "not available" };
            let properties = if on {
                json!({"device.product.name": model})
            } else {
                json!({})
            };
            json!({"availability": availability, "properties": properties, "profiles": [profile]})
        };
        json!([{"name": "alsa_card.gpu", "active_profile": self.profile,
            "profiles": {"tv": {"priority": 2}, "wide": {"priority": 1}},
            "ports": {"hdmi-output-0": port(!tv, "LG WIDE", "wide"),
                      "hdmi-output-3": port(tv, "LG TV", "tv")}}])
    }

    fn sinks_json(&self) -> Value {
        let sink = |name: &str, port: &str| {
            let (mute, volume) = self.volumes.get(name).copied().unwrap_or((false, 1));
            json!({"name": name, "description": "(null)", "active_port": port, "mute": mute,
                "channel_map": "front-left,front-right",
                "volume": {"front-left": {"value": volume}, "front-right": {"value": volume}},
                "properties": {"device.description": "Speakers"}})
        };
        let gpu = if self.profile == "tv" {
            sink(TV_SINK, "hdmi-output-3")
        } else {
            sink("alsa_output.gpu.wide", "hdmi-output-0")
        };
        json!([sink(SPEAKERS, "analog-output"), gpu])
    }

    fn kscreen(&mut self, args: &[&str]) {
        let main_was_on = self.screens["HDMI-A-3"].0;
        for arg in args.iter().filter(|_| !self.stuck) {
            let parts: Vec<&str> = arg.splitn(4, '.').collect();
            let screen = self.screens.get_mut(parts[1]).unwrap();
            match (parts[2], parts.get(3)) {
                ("enable", _) => screen.0 = true,
                ("disable", _) => screen.0 = false,
                ("mode", Some(id)) => screen.1 = (*id).to_owned(),
                ("position", Some(p)) => screen.2 = p.split_once(',').unwrap().0.parse().unwrap(),
                ("priority", Some(p)) => screen.3 = p.parse().unwrap(),
                other => panic!("unknown setting {other:?}"),
            }
        }
        assert!(self.screens.values().any(|s| s.0), "no screen left on");
        let tv = self.screens.get("DP-3").is_some_and(|s| s.0);
        let main_went_off = main_was_on && !self.screens["HDMI-A-3"].0;
        self.picture =
            tv && !main_went_off && (self.picture || args.contains(&"output.DP-3.enable"));
    }

    fn pactl(&mut self, args: &[&str]) {
        match args {
            ["set-card-profile", _, profile] => self.profile = (*profile).to_owned(),
            ["set-default-sink", sink] => self.default_sink = (*sink).to_owned(),
            ["set-sink-mute", sink, on] => {
                self.volumes.entry((*sink).to_owned()).or_default().0 = *on == "1";
            }
            ["set-sink-volume", sink, volume, ..] => {
                let value = if *volume == "100%" {
                    65_536
                } else {
                    volume.parse().unwrap()
                };
                self.volumes.entry((*sink).to_owned()).or_default().1 = value;
            }
            other => panic!("unknown pactl {other:?}"),
        }
    }
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Pc>>);

impl Runner for Fake {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        let mut pc = self.0.lock().unwrap();
        match program {
            "kscreen-doctor" => pc.kscreen(args),
            "pactl" => pc.pactl(args),
            _ => {}
        }
        Ok(())
    }

    fn output(&self, program: &str, args: &[&str]) -> Option<String> {
        let pc = self.0.lock().unwrap();
        match (program, args.last().copied()) {
            ("kscreen-doctor", _) => Some(pc.screens_json().to_string()),
            ("pactl", Some("cards")) => Some(pc.cards_json().to_string()),
            ("pactl", Some("sinks")) => Some(pc.sinks_json().to_string()),
            ("pw-metadata", _) => Some(format!(
                "Found\nupdate: id:0 key:'default.configured.audio.sink' value:'{{\"name\": \"{}\"}}' type:'x'\n",
                pc.default_sink
            )),
            _ => None,
        }
    }
}

struct Bench {
    _dir: tempfile::TempDir,
    pc: Arc<Mutex<Pc>>,
    setup: Arc<DesktopSetup>,
}

fn bench() -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Mutex::new(Pc::new()));
    let setup = Arc::new(DesktopSetup {
        runner: Box::new(Fake(pc.clone())),
        file: dir.path().join("data/desktop-setup.json"),
        screens: true,
        guard: None,
        runtime_dir: None,
        model: |plug| {
            let found = PLUGS.iter().find(|(name, ..)| *name == plug)?;
            Some(found.1.to_owned())
        },
        sleep: |_| {},
    });
    Bench {
        _dir: dir,
        pc,
        setup,
    }
}

fn tv() -> ConsoleSetup {
    ConsoleSetup {
        enabled: true,
        screens: vec!["DP-3".into()],
        main_screen: "DP-3".into(),
        sound: SoundChoice::Screen("DP-3".into()),
        ..ConsoleSetup::default()
    }
}

fn sound(b: &Bench, wanted: &ConsoleSetup) {
    b.setup.apply_sound(wanted, &AtomicBool::new(false));
}

#[test]
fn tv_alone_with_its_sound_then_everything_back() {
    let b = bench();
    b.setup.enter(&tv()).unwrap();
    sound(&b, &tv());
    {
        let pc = b.pc.lock().unwrap();
        let on: Vec<_> = pc.screens.iter().filter(|(_, s)| s.0).collect();
        assert_eq!(on.len(), 1);
        assert!(pc.picture, "main screen off before the TV is on");
        assert_eq!(pc.screens["DP-3"], (true, "23".into(), 0, 1), "smooth mode");
        assert_eq!(pc.default_sink, TV_SINK);
        assert_eq!(pc.volumes[TV_SINK], (false, 65_536));
        assert_eq!(pc.volumes[SPEAKERS], (true, 30_000), "untouched");
    }
    b.setup.restore().unwrap();
    let mut wanted = Pc::new();
    wanted.volumes.insert(TV_SINK.into(), (false, 65_536));
    assert_eq!(*b.pc.lock().unwrap(), wanted);
    assert!(!b.setup.file.exists());
    b.setup.restore().unwrap();
}

#[test]
fn without_a_bridge_screen_everything_changes_at_once() {
    let b = bench();
    b.pc.lock().unwrap().screens.get_mut("DP-2").unwrap().0 = false;
    let (json, now) = b.setup.read_screens().unwrap();
    let targets = tv().layout(&now).unwrap();
    let steps = screens::steps(&json, &now, &targets);
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].on, ["DP-3"]);
    b.setup.enter(&tv()).unwrap();
}

#[test]
fn a_side_screen_that_stays_on_is_the_bridge() {
    let b = bench();
    let wanted = ConsoleSetup {
        screens: vec!["DP-3".into(), "DP-2".into()],
        ..tv()
    };
    b.setup.enter(&wanted).unwrap();
    let pc = b.pc.lock().unwrap();
    assert!(pc.picture && pc.screens["DP-2"].0 && !pc.screens["HDMI-A-3"].0);
}

#[test]
fn volume_of_a_desktop_output_is_put_back() {
    let b = bench();
    let wanted = ConsoleSetup {
        sound: SoundChoice::Output(SPEAKERS.into()),
        ..tv()
    };
    b.setup.enter(&wanted).unwrap();
    sound(&b, &wanted);
    assert_eq!(b.pc.lock().unwrap().volumes[SPEAKERS], (false, 65_536));
    b.setup.restore().unwrap();
    assert_eq!(*b.pc.lock().unwrap(), Pc::new());
}

#[test]
fn unplugged_console_screen_changes_nothing() {
    let b = bench();
    b.pc.lock().unwrap().screens.remove("DP-3");
    let before = b.pc.lock().unwrap().clone();
    assert!(b.setup.enter(&tv()).is_err());
    assert_eq!(*b.pc.lock().unwrap(), before);
    assert!(!b.setup.file.exists());
}

#[test]
fn refused_change_is_an_error() {
    let b = bench();
    b.pc.lock().unwrap().stuck = true;
    assert!(b.setup.enter(&tv()).is_err());
    assert!(!b.setup.file.exists(), "the desktop was still in place");
}

#[test]
fn an_interrupted_console_never_becomes_the_desktop() {
    let b = bench();
    b.setup.enter(&tv()).unwrap();
    // Crash without a guard, then console mode again.
    b.setup.enter(&tv()).unwrap();
    b.setup.restore().unwrap();
    assert_eq!(b.pc.lock().unwrap().screens, Pc::new().screens);
}

#[test]
fn saved_state_is_kept_until_the_screens_are_back() {
    let b = bench();
    b.setup.enter(&tv()).unwrap();
    b.pc.lock().unwrap().stuck = true;
    assert!(b.setup.restore().is_err());
    assert!(b.setup.file.exists());
    b.pc.lock().unwrap().stuck = false;
    b.setup.restore().unwrap();
    assert_eq!(b.pc.lock().unwrap().screens, Pc::new().screens);
}

#[test]
fn dedicated_session_only_changes_the_sound() {
    let mut b = bench();
    Arc::get_mut(&mut b.setup).unwrap().screens = false;
    b.pc.lock().unwrap().screens.get_mut("DP-3").unwrap().0 = true;
    let before = b.pc.lock().unwrap().screens.clone();
    b.setup.enter(&tv()).unwrap();
    sound(&b, &tv());
    assert_eq!(b.pc.lock().unwrap().default_sink, TV_SINK);
    b.setup.restore().unwrap();
    let pc = b.pc.lock().unwrap();
    assert_eq!((&pc.screens, pc.default_sink.as_str()), (&before, SPEAKERS));
}

#[test]
fn active_restores_when_dropped() {
    let b = bench();
    let active = Active::start(b.setup.clone(), tv()).unwrap();
    assert!(b.setup.file.exists());
    active.leave();
    assert!(!b.setup.file.exists());
    drop(active);
    let pc = b.pc.lock().unwrap();
    assert_eq!(
        (&pc.screens, pc.default_sink.as_str()),
        (&Pc::new().screens, SPEAKERS)
    );
}

#[test]
fn settings_see_screens_and_speakers() {
    let found = bench().setup.detect().unwrap();
    let names: Vec<&str> = found.screens.iter().map(Screen::label).collect();
    assert_eq!(names, ["DELL", "LG WIDE", "LG TV"], "screens in use first");
    assert_eq!(found.sounds.len(), 1, "screen outputs are not listed here");
    assert_eq!(found.sounds[0].label, "Speakers");
}

#[test]
fn main_screen_script_names_the_plug() {
    assert!(placement::script("DP-3").contains("const name = \"DP-3\";"));
}
