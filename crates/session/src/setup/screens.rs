//! Screens through KDE's `kscreen-doctor`: JSON list → `Screen`s, and the arguments that apply a
//! console layout or put a saved one back. Pure (text in, text out); `setup` runs the commands.

use lico_core::model::setup::{Screen, ScreenMode, ScreenTarget, main_screen, mhz};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Program listing (`-j`) and changing the screens.
pub const PROGRAM: &str = "kscreen-doctor";

/// Connected screens of `kscreen-doctor -j`; `model` gives the model of a plug. `None` if the
/// text is not what we expect.
pub fn parse(json: &str, model: impl Fn(&str) -> Option<String>) -> Option<Vec<Screen>> {
    let root: Value = serde_json::from_str(json).ok()?;
    let outputs = root.get("outputs")?.as_array()?;
    Some(
        outputs
            .iter()
            .filter(|o| flag(o, "connected"))
            .filter_map(|o| screen(o, &model))
            .collect(),
    )
}

fn flag(output: &Value, key: &str) -> bool {
    output.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn int(value: Option<&Value>) -> Option<i32> {
    value?.as_i64().and_then(|n| i32::try_from(n).ok())
}

fn screen(output: &Value, model: &impl Fn(&str) -> Option<String>) -> Option<Screen> {
    let connector = output
        .get("name")?
        .as_str()
        .filter(|n| !n.is_empty())?
        .to_owned();
    let listed: Vec<(&str, ScreenMode)> = output
        .get("modes")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(mode)
        .collect();
    let current = output.get("currentModeId").and_then(Value::as_str);
    let pos = output.get("pos");
    // 1 none, 2 left, 4 inverted, 8 right, then the same mirrored (16 to 128).
    let rotation = int(output.get("rotation")).unwrap_or(1);
    Some(Screen {
        model: model(&connector).unwrap_or_default(),
        enabled: flag(output, "enabled"),
        priority: int(output.get("priority"))
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or(0),
        mode: listed
            .iter()
            .find(|(id, _)| Some(*id) == current)
            .map(|(_, m)| *m),
        modes: listed.into_iter().map(|(_, m)| m).collect(),
        x: int(pos.and_then(|p| p.get("x"))).unwrap_or(0),
        y: int(pos.and_then(|p| p.get("y"))).unwrap_or(0),
        scale: output.get("scale").and_then(Value::as_f64).unwrap_or(1.0),
        portrait: matches!(rotation, 2 | 8 | 32 | 128),
        connector,
    })
}

fn mode(value: &Value) -> Option<(&str, ScreenMode)> {
    let size = value.get("size")?;
    let side = |key: &str| u32::try_from(size.get(key)?.as_u64()?).ok();
    let mode = ScreenMode {
        width: side("width")?,
        height: side("height")?,
        refresh_mhz: mhz(value.get("refreshRate")?.as_f64()?)?,
    };
    Some((value.get("id")?.as_str()?, mode))
}

/// Ids of the modes of each plug, needed because `1920x1080@60` may name two modes (60 and
/// 59.94 Hz) and ids change when a screen is plugged in again.
pub fn mode_id(json: &str, connector: &str, wanted: ScreenMode) -> Option<String> {
    let root: Value = serde_json::from_str(json).ok()?;
    let output = root
        .get("outputs")?
        .as_array()?
        .iter()
        .find(|o| o.get("name").and_then(Value::as_str) == Some(connector))?;
    output
        .get("modes")?
        .as_array()?
        .iter()
        .filter_map(mode)
        .filter(|(_, m)| (m.width, m.height) == (wanted.width, wanted.height))
        .min_by_key(|(_, m)| m.refresh_mhz.abs_diff(wanted.refresh_mhz))
        .map(|(id, _)| id.to_owned())
}

/// State of one screen to put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedScreen {
    pub connector: String,
    pub enabled: bool,
    pub mode: Option<String>,
    pub x: i32,
    pub y: i32,
    pub priority: u32,
}

impl From<&Screen> for SavedScreen {
    fn from(s: &Screen) -> Self {
        Self {
            connector: s.connector.clone(),
            enabled: s.enabled,
            mode: s.mode.map(|m| m.to_string()),
            x: s.x,
            y: s.y,
            priority: s.priority,
        }
    }
}

/// Saved layout as targets, without screens unplugged since; `None` when no saved screen that
/// was on is still there (keep what is shown now).
pub fn saved_targets(saved: &[SavedScreen], now: &[Screen]) -> Option<Vec<ScreenTarget>> {
    let targets: Vec<ScreenTarget> = saved
        .iter()
        .filter(|s| s.enabled && now.iter().any(|n| n.connector == s.connector))
        .map(|s| ScreenTarget {
            connector: s.connector.clone(),
            mode: s.mode.as_deref().and_then(ScreenMode::parse),
            x: s.x,
            y: s.y,
            priority: s.priority,
        })
        .collect();
    (!targets.is_empty()).then_some(targets)
}

/// One `kscreen-doctor` call and the plugs that must be on once it is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub args: Vec<String>,
    pub on: Vec<String>,
}

/// Calls turning on `targets` and turning off every other plugged screen. `json` is the current
/// list (mode ids).
///
/// NVIDIA/KWin leave a newly lit screen black when the desktop's main screen goes off with or
/// after it. So when another lit screen can bridge the gap: main screen off, new screens on,
/// then the rest off. Otherwise everything at once.
pub fn steps(json: &str, now: &[Screen], targets: &[ScreenTarget]) -> Vec<Step> {
    let wanted = |s: &Screen| targets.iter().any(|t| t.connector == s.connector);
    let off = |s: &&Screen| format!("output.{}.disable", s.connector);
    let names = |list: &[&Screen]| list.iter().map(|s| s.connector.clone()).collect::<Vec<_>>();
    let all: Vec<String> = targets.iter().map(|t| t.connector.clone()).collect();
    let mut set = target_arguments(json, targets);

    let lights_one = now.iter().any(|s| !s.enabled && wanted(s));
    let main = main_screen(now).filter(|m| lights_one && !wanted(m));
    let bridge: Vec<&Screen> = now
        .iter()
        .filter(|s| s.enabled && main.is_some_and(|m| m.connector != s.connector))
        .collect();
    let Some(main) = main.filter(|_| !bridge.is_empty()) else {
        set.extend(now.iter().filter(|s| !wanted(s)).map(|s| off(&s)));
        return vec![Step { args: set, on: all }];
    };

    let leaving: Vec<&Screen> = bridge.iter().filter(|s| !wanted(s)).copied().collect();
    // Out of the way of the new layout until they go off.
    let mut x = targets.iter().map(right_edge).max().unwrap_or(0);
    for s in &leaving {
        set.push(format!("output.{}.position.{x},0", s.connector));
        x += s.mode.map_or(0, |m| pixels(m.width.max(m.height)));
    }
    let mut lit = all.clone();
    lit.extend(names(&leaving));
    let mut steps = vec![
        Step {
            args: vec![off(&main)],
            on: names(&bridge),
        },
        Step { args: set, on: lit },
    ];
    if !leaving.is_empty() {
        steps.push(Step {
            args: leaving.iter().map(off).collect(),
            on: all,
        });
    }
    steps
}

fn pixels(side: u32) -> i32 {
    i32::try_from(side).unwrap_or(0)
}

fn right_edge(target: &ScreenTarget) -> i32 {
    target.x + target.mode.map_or(0, |m| pixels(m.width.max(m.height)))
}

fn target_arguments(json: &str, targets: &[ScreenTarget]) -> Vec<String> {
    let mut args = Vec::new();
    for t in targets {
        let name = &t.connector;
        args.push(format!("output.{name}.enable"));
        if let Some(id) = t.mode.and_then(|m| mode_id(json, name, m)) {
            args.push(format!("output.{name}.mode.{id}"));
        }
        args.push(format!("output.{name}.position.{},{}", t.x, t.y));
        if t.priority > 0 {
            args.push(format!("output.{name}.priority.{}", t.priority));
        }
    }
    args
}

/// Whether exactly the screens on plugs `on` are on.
pub fn applied(now: &[Screen], on: &[String]) -> bool {
    now.iter().all(|s| s.enabled == on.contains(&s.connector))
}
