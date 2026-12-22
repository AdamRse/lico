//! Virtual Xbox 360 pad (uinput) playing a fixed scenario, to test lico without a real gamepad.
//! Default: A, d-pad right held 1 s (repeats), stick left, Guide, then Select+Start held
//! 3.5 s (emergency exit). Needs write access to /dev/uinput (group `input` on most distros).
//! Run `cargo run -p input --example pad_monitor` in one terminal, then this one in another.
//! `-- console` plays a console UI walk instead (1.5 s between presses, for screenshots):
//! Right, Right, Down, A (game page), B, Start (menu; not Guide, which also wakes a running
//! Steam client), Down, A (settings), B, Y, Right, A (filter),
//! then Select+Start held 3.5 s (lico leaves console mode).
//! `-- combo` only holds Select+Start for 2.5 s (starts console mode through `lico --background`,
//! too short for the emergency exit).
#![allow(clippy::unwrap_used)] // throwaway dev tool: any failure should just stop it

use std::thread::sleep;
use std::time::Duration;

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode as Abs, AttributeSet, BusType, InputEvent, InputId, KeyCode,
    UinputAbsSetup,
};

fn main() {
    let mut keys = AttributeSet::<KeyCode>::new();
    for key in [
        KeyCode::BTN_SOUTH,
        KeyCode::BTN_EAST,
        KeyCode::BTN_NORTH,
        KeyCode::BTN_WEST,
        KeyCode::BTN_TL,
        KeyCode::BTN_TR,
        KeyCode::BTN_SELECT,
        KeyCode::BTN_START,
        KeyCode::BTN_MODE,
        KeyCode::BTN_THUMBL,
        KeyCode::BTN_THUMBR,
    ] {
        keys.insert(key);
    }
    let stick = AbsInfo::new(0, -32768, 32767, 16, 128, 0);
    let trigger = AbsInfo::new(0, 0, 255, 0, 0, 0);
    let hat = AbsInfo::new(0, -1, 1, 0, 0, 0);
    let mut builder = VirtualDevice::builder()
        .unwrap()
        .name("lico fake Xbox 360 pad")
        // Microsoft X-Box 360 pad ids, so SDL mappings recognise it.
        .input_id(InputId::new(BusType::BUS_USB, 0x045e, 0x028e, 0x0114))
        .with_keys(&keys)
        .unwrap();
    for (axis, info) in [
        (Abs::ABS_X, stick),
        (Abs::ABS_Y, stick),
        (Abs::ABS_RX, stick),
        (Abs::ABS_RY, stick),
        (Abs::ABS_Z, trigger),
        (Abs::ABS_RZ, trigger),
        (Abs::ABS_HAT0X, hat),
        (Abs::ABS_HAT0Y, hat),
    ] {
        builder = builder
            .with_absolute_axis(&UinputAbsSetup::new(axis, info))
            .unwrap();
    }
    let mut pad = builder.build().unwrap();
    println!("virtual pad created, waiting for listeners...");
    sleep(Duration::from_secs(2));

    let key = |code: KeyCode, value: i32| *evdev::KeyEvent::new(code, value);
    let abs = |code: Abs, value: i32| *evdev::AbsoluteAxisEvent::new(code, value);
    let mut step = |label: &str, events: &[InputEvent], wait_ms: u64| {
        println!("{label}");
        pad.emit(events).unwrap();
        sleep(Duration::from_millis(wait_ms));
    };

    let scenario = std::env::args().nth(1);
    if scenario.as_deref() == Some("console") {
        let hat_x = |v| abs(Abs::ABS_HAT0X, v);
        let hat_y = |v| abs(Abs::ABS_HAT0Y, v);
        let walk: [(&str, InputEvent, InputEvent); 12] = [
            ("right", hat_x(1), hat_x(0)),
            ("right", hat_x(1), hat_x(0)),
            ("down", hat_y(1), hat_y(0)),
            (
                "A: open game page",
                key(KeyCode::BTN_SOUTH, 1),
                key(KeyCode::BTN_SOUTH, 0),
            ),
            (
                "B: back",
                key(KeyCode::BTN_EAST, 1),
                key(KeyCode::BTN_EAST, 0),
            ),
            (
                "Start: menu",
                key(KeyCode::BTN_START, 1),
                key(KeyCode::BTN_START, 0),
            ),
            ("down", hat_y(1), hat_y(0)),
            (
                "A: settings",
                key(KeyCode::BTN_SOUTH, 1),
                key(KeyCode::BTN_SOUTH, 0),
            ),
            (
                "B: back",
                key(KeyCode::BTN_EAST, 1),
                key(KeyCode::BTN_EAST, 0),
            ),
            // xpad sends the Y button as BTN_WEST (= BTN_Y) and X as BTN_NORTH (= BTN_X).
            (
                "Y: filters",
                key(KeyCode::BTN_WEST, 1),
                key(KeyCode::BTN_WEST, 0),
            ),
            ("right", hat_x(1), hat_x(0)),
            (
                "A: Steam filter",
                key(KeyCode::BTN_SOUTH, 1),
                key(KeyCode::BTN_SOUTH, 0),
            ),
        ];
        for (label, press, release) in walk {
            step(label, &[press], 80);
            step("", &[release], 1420);
        }
    } else if scenario.as_deref() != Some("combo") {
        default_scenario(&mut step, key, abs);
    }
    let hold_ms = match scenario.as_deref() {
        Some("combo") => 2500,
        _ => 3500,
    };
    step(
        "Select+Start held",
        &[key(KeyCode::BTN_SELECT, 1), key(KeyCode::BTN_START, 1)],
        hold_ms,
    );
    step(
        "Select+Start released",
        &[key(KeyCode::BTN_SELECT, 0), key(KeyCode::BTN_START, 0)],
        500,
    );
}

/// A, held d-pad, stick, Guide (input layer check).
fn default_scenario(
    step: &mut impl FnMut(&str, &[InputEvent], u64),
    key: impl Fn(KeyCode, i32) -> InputEvent,
    abs: impl Fn(Abs, i32) -> InputEvent,
) {
    step("A press", &[key(KeyCode::BTN_SOUTH, 1)], 100);
    step("A release", &[key(KeyCode::BTN_SOUTH, 0)], 300);
    step("d-pad right held 1 s", &[abs(Abs::ABS_HAT0X, 1)], 1000);
    step("d-pad released", &[abs(Abs::ABS_HAT0X, 0)], 300);
    step("stick left", &[abs(Abs::ABS_X, -30000)], 100);
    step("stick centered", &[abs(Abs::ABS_X, 0)], 300);
    step("Guide press", &[key(KeyCode::BTN_MODE, 1)], 100);
    step("Guide release", &[key(KeyCode::BTN_MODE, 0)], 300);
}
