//! Tests of the console setup rules, on the screens of a real PC (three monitors, a 4K TV that
//! only does 24/30 Hz in 4K).

use super::*;

fn modes(list: &[&str]) -> Vec<ScreenMode> {
    list.iter().map(|m| ScreenMode::parse(m).unwrap()).collect()
}

fn screen(connector: &str, enabled: bool, x: i32, priority: u32, list: &[&str]) -> Screen {
    Screen {
        connector: connector.into(),
        model: String::new(),
        enabled,
        priority,
        mode: modes(list).first().copied(),
        modes: modes(list),
        x,
        y: 0,
        scale: 1.0,
        portrait: false,
    }
}

fn desk() -> Vec<Screen> {
    vec![
        screen("DP-4", true, 4480, 3, &["1920x1080@60"]),
        screen(
            "DP-3",
            false,
            0,
            1,
            &[
                "4096x2160@24",
                "3840x2160@29.97",
                "1920x1080@59.94",
                "1920x1080@60",
                "640x480@60",
            ],
        ),
        screen("DP-2", true, 0, 2, &["1920x1080@60"]),
        screen("HDMI-A-3", true, 1920, 1, &["2560x1080@74.99"]),
    ]
}

fn setup(main: &str, on: &[&str]) -> ConsoleSetup {
    ConsoleSetup {
        enabled: true,
        main_screen: main.into(),
        screens: on.iter().map(|s| (*s).to_owned()).collect(),
        ..ConsoleSetup::default()
    }
}

#[test]
fn modes_round_trip() {
    for text in ["1920x1080@60", "1920x1080@59.94", "3840x2160@120"] {
        assert_eq!(ScreenMode::parse(text).unwrap().to_string(), text);
    }
    assert_eq!(ScreenMode::parse("1920x1080@59.94").unwrap().hz(), 60);
    for bad in ["", "1920x1080", "x@60", "0x1080@60", "1920x1080@0", "a@NaN"] {
        assert_eq!(ScreenMode::parse(bad), None, "{bad}");
    }
}

#[test]
fn sound_choices_round_trip() {
    for text in ["", "screen:DP-3", "output:alsa_output.pci:1.analog"] {
        assert_eq!(SoundChoice::parse(text).unwrap().to_string(), text);
    }
    assert_eq!(SoundChoice::parse("screen:"), None);
    assert_eq!(SoundChoice::parse("tv"), None);
}

#[test]
fn disabled_screens_are_never_the_main_one() {
    assert_eq!(main_screen(&desk()).unwrap().connector, "HDMI-A-3");
    assert_eq!(main_screen(&[]), None);
}

#[test]
fn tv_alone_uses_its_largest_smooth_mode() {
    let layout = setup("DP-3", &["DP-3"]).layout(&desk()).unwrap();
    assert_eq!(layout.len(), 1);
    assert_eq!(layout[0].connector, "DP-3");
    assert_eq!(layout[0].mode.unwrap().to_string(), "1920x1080@60");
    assert_eq!((layout[0].x, layout[0].priority), (0, 1));
}

#[test]
fn chosen_mode_wins_and_an_unknown_one_is_automatic() {
    let mut wanted = setup("DP-3", &[]);
    wanted.mode = ScreenMode::parse("3840x2160@30");
    let mode = |s: &ConsoleSetup| s.layout(&desk()).unwrap()[0].mode.unwrap().to_string();
    assert_eq!(mode(&wanted), "3840x2160@29.97");
    wanted.mode = ScreenMode::parse("2560x1440@144");
    assert_eq!(mode(&wanted), "1920x1080@60");
}

#[test]
fn other_screens_follow_in_desktop_order() {
    let layout = setup("DP-3", &["DP-4", "DP-2", "GONE-1"])
        .layout(&desk())
        .unwrap();
    let places: Vec<_> = layout
        .iter()
        .map(|t| (t.connector.as_str(), t.x, t.priority))
        .collect();
    assert_eq!(
        places,
        [("DP-3", 0, 1), ("DP-2", 1920, 2), ("DP-4", 3840, 3)]
    );
}

#[test]
fn scale_and_rotation_change_the_width() {
    let mut screens = desk();
    screens[1].scale = 1.5;
    screens[2].portrait = true;
    let layout = setup("DP-3", &["DP-2", "DP-4"]).layout(&screens).unwrap();
    assert_eq!((layout[1].x, layout[2].x), (1280, 1280 + 1080));
}

#[test]
fn nothing_changes_without_the_main_screen() {
    assert_eq!(setup("HDMI-A-9", &["DP-2"]).layout(&desk()), None);
}

#[test]
fn offered_modes_are_short_and_sorted() {
    let list: Vec<String> = desk()[1]
        .choices()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(list, ["4096x2160@24", "3840x2160@29.97", "1920x1080@60"]);
}
