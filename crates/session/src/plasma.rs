//! What the dedicated session needs from Plasma before leaving it: a clean logout
//! (`org.kde.Shutdown`, applications may ask to save) and the name of the main screen
//! (`kscreen-doctor`). Pure command/JSON helpers; `sddm` runs them.

use serde_json::Value;

/// Lists the screens as JSON on standard output.
pub const SCREENS: (&str, &[&str]) = ("kscreen-doctor", &["-j"]);

/// Asks Plasma to log out without its confirmation screen.
pub const LOGOUT: (&str, &[&str]) = (
    "gdbus",
    &[
        "call",
        "--session",
        "--dest",
        "org.kde.Shutdown",
        "--object-path",
        "/Shutdown",
        "--method",
        "org.kde.Shutdown.logout",
    ],
);

/// Connector name (`HDMI-A-1`) of the main screen: the enabled one with the best priority.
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
}
