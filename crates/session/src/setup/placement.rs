//! Keeps new windows (lico, the games) on the console's main screen when several screens stay
//! on: KWin opens windows on the screen of the mouse. A small KWin script, loaded while console
//! mode lasts. Used by `setup` only; `kwin` does the same for the Guide menu.

use std::path::Path;

use crate::sddm::Runner;

const NAME: &str = "lico-main-screen";

/// Script moving each new normal window to screen `connector`.
pub fn script(connector: &str) -> String {
    format!(
        "const name = \"{connector}\";
function place(w) {{
    const screen = (workspace.screens || []).find(s => s.name === name);
    if (screen && w.normalWindow && w.output !== screen) {{ workspace.sendClientToScreen(w, screen); }}
}}
if (workspace.windowAdded) {{ workspace.windowAdded.connect(place); }}
"
    )
}

fn call(runner: &dyn Runner, method: &str, args: &[&str]) -> Result<(), String> {
    let method = format!("org.kde.kwin.Scripting.{method}");
    let mut all = vec![
        "call",
        "--session",
        "--dest",
        "org.kde.KWin",
        "--object-path",
        "/Scripting",
        "--method",
        &method,
    ];
    all.extend_from_slice(args);
    runner.run("gdbus", &all)
}

/// Loads the script (its file is written to `dir`).
pub fn start(runner: &dyn Runner, dir: &Path, connector: &str) -> Result<(), String> {
    let file = dir.join(format!("{NAME}.js"));
    std::fs::write(&file, script(connector)).map_err(|e| e.to_string())?;
    stop(runner);
    let result = call(runner, "loadScript", &[&file.to_string_lossy(), NAME])
        .and_then(|()| call(runner, "start", &[]));
    let _ = std::fs::remove_file(&file);
    result
}

/// Unloads the script; nothing happens if it is not loaded.
pub fn stop(runner: &dyn Runner) {
    let _ = call(runner, "unloadScript", &[NAME]);
}
