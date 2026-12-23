//! Main screen of the desktop, as a kernel plug name (`HDMI-A-1`) for gamescope: `find` asks
//! Plasma (`kscreen-doctor`), then Mutter/Muffin (GNOME, Cinnamon) or X11 (`xrandr`), else takes
//! the only lit screen. Runs commands through `Runner`; the text is read by pure functions.

use std::path::Path;

use serde_json::Value;

use crate::dedicated::Runner;

/// Lists the screens as JSON on standard output.
pub const SCREENS: (&str, &[&str]) = ("kscreen-doctor", &["-j"]);

/// Screens of the kernel (`card1-HDMI-A-1/enabled`...).
pub const DRM: &str = "/sys/class/drm";

/// Main screen of a desktop other than Plasma; `drm` is `DRM` outside tests. `None` = unknown:
/// gamescope chooses. A name the kernel does not know as a lit screen is not used: X11 drivers
/// have names of their own.
pub fn find(runner: &dyn Runner, drm: &Path) -> Option<String> {
    let lit = lit_screens(drm);
    let known = |name: String| lit.contains(&name).then_some(name);
    let mutter = |service: &str, path: &str| {
        let args = [
            "--user",
            "--json=short",
            "call",
            service,
            path,
            service,
            "GetCurrentState",
        ];
        mutter_primary(&runner.output("busctl", &args)?)
    };
    mutter(
        "org.gnome.Mutter.DisplayConfig",
        "/org/gnome/Mutter/DisplayConfig",
    )
    .or_else(|| {
        mutter(
            "org.cinnamon.Muffin.DisplayConfig",
            "/org/cinnamon/Muffin/DisplayConfig",
        )
    })
    .and_then(known)
    .or_else(|| known(xrandr_primary(&runner.output("xrandr", &["--query"])?)?))
    .or_else(|| match lit.as_slice() {
        [only] => Some(only.clone()),
        _ => None,
    })
}

/// Plugs of the screens in use.
fn lit_screens(drm: &Path) -> Vec<String> {
    let is = |dir: &Path, file: &str, value: &str| {
        std::fs::read_to_string(dir.join(file)).is_ok_and(|t| t.trim() == value)
    };
    std::fs::read_dir(drm)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| is(p, "status", "connected") && is(p, "enabled", "enabled"))
        .filter_map(|p| Some(p.file_name()?.to_str()?.split_once('-')?.1.to_owned()))
        .collect()
}

/// Primary screen in Mutter's `GetCurrentState`: `[serial, monitors, logical monitors, ...]`, a
/// logical monitor being `[x, y, scale, transform, primary, [[plug, ...], ...], ...]`.
fn mutter_primary(json: &str) -> Option<String> {
    let root: Value = serde_json::from_str(json).ok()?;
    let main = root
        .get("data")?
        .get(2)?
        .as_array()?
        .iter()
        .find(|m| m.get(4).and_then(Value::as_bool) == Some(true))?;
    main.get(5)?.get(0)?.get(0)?.as_str().map(str::to_owned)
}

/// Primary output of `xrandr`, with the kernel's name: `HDMI-1` is `HDMI-A-1`.
fn xrandr_primary(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains(" connected primary"))?;
    let name = line.split_whitespace().next()?;
    Some(match name.strip_prefix("HDMI-") {
        Some(n) if n.chars().all(|c| c.is_ascii_digit()) => format!("HDMI-A-{n}"),
        _ => name.to_owned(),
    })
}

/// Connector name (`HDMI-A-1`) of Plasma's main screen: the enabled one with the best priority.
/// Disabled screens also have a priority and must be skipped (often a TV that is off).
pub fn main_screen(json: &str) -> Option<String> {
    let root: Value = serde_json::from_str(json).ok()?;
    let on = |o: &&Value, key: &str| o.get(key).and_then(Value::as_bool).unwrap_or(false);
    root.get("outputs")?
        .as_array()?
        .iter()
        .filter(|o| on(o, "enabled") && on(o, "connected"))
        .min_by_key(|o| match o.get("priority").and_then(Value::as_u64) {
            None | Some(0) => u64::MAX,
            Some(priority) => priority,
        })?
        .get("name")?
        .as_str()
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_screen_skips_disabled_ones() {
        let json = r#"{"outputs":[
            {"name":"DP-4","enabled":true,"connected":true,"priority":3},
            {"name":"DP-3","enabled":false,"connected":true,"priority":1},
            {"name":"HDMI-A-3","enabled":true,"connected":true,"priority":1}]}"#;
        assert_eq!(main_screen(json).as_deref(), Some("HDMI-A-3"));
        assert_eq!(main_screen(r#"{"outputs":[]}"#), None);
        assert_eq!(main_screen("oops"), None);
    }

    /// Answers `busctl` for one service, and `xrandr`.
    struct Pc {
        mutter: Option<&'static str>,
        xrandr: Option<&'static str>,
    }

    impl Runner for Pc {
        fn run(&self, _: &str, _: &[&str]) -> Result<(), String> {
            Ok(())
        }
        fn output(&self, program: &str, args: &[&str]) -> Option<String> {
            match program {
                "busctl" => self.mutter.filter(|_| args[3].contains("Mutter")),
                _ => self.xrandr,
            }
            .map(str::to_owned)
        }
    }

    fn drm(lit: &[&str]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for (name, enabled) in lit
            .iter()
            .map(|n| (*n, "enabled"))
            .chain([("DP-9", "disabled")])
        {
            let dir = tmp.path().join(format!("card1-{name}"));
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("status"), "connected\n").unwrap();
            std::fs::write(dir.join("enabled"), format!("{enabled}\n")).unwrap();
        }
        std::fs::create_dir(tmp.path().join("card1")).unwrap();
        tmp
    }

    #[test]
    fn other_desktops_are_asked_in_turn() {
        let two = drm(&["HDMI-A-1", "DP-2"]);
        let main = |mutter, xrandr| find(&Pc { mutter, xrandr }, two.path());
        let state = r#"{"type":"ua(x)","data":[7,[],[
            [0,0,1.0,0,false,[["HDMI-A-1","a","b","c"]],{}],
            [1920,0,1.0,0,true,[["DP-2","a","b","c"]],{}]],{}]}"#;
        assert_eq!(main(Some(state), None).as_deref(), Some("DP-2"));
        let x = "DP-2 connected 1920x1080+1920+0\nHDMI-1 connected primary 1920x1080+0+0\n";
        assert_eq!(main(None, Some(x)).as_deref(), Some("HDMI-A-1"));
        // Names of NVIDIA's X11 driver are not the kernel's.
        assert_eq!(main(None, Some("DP-0 connected primary 1x1+0+0")), None);
        assert_eq!(main(None, None), None);
        let one = drm(&["eDP-1"]);
        let nothing = Pc {
            mutter: None,
            xrandr: None,
        };
        assert_eq!(find(&nothing, one.path()).as_deref(), Some("eDP-1"));
    }
}
