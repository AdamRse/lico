//! Keeps new windows (lico, the games) on the console's main screen when several screens stay
//! on: KWin opens windows on the screen of the mouse. A small KWin script, loaded while console
//! mode lasts. Used by `setup` only; `kwin` does the same for the Guide menu.

use std::path::Path;

use crate::dedicated::Runner;
use crate::kwin_script;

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

/// Loads the script (its file is written to `dir`).
pub fn start(runner: &dyn Runner, dir: &Path, connector: &str) -> Result<(), String> {
    kwin_script::load(runner, dir, NAME, &script(connector))
}

/// Unloads the script; nothing happens if it is not loaded.
pub fn stop(runner: &dyn Runner) {
    kwin_script::unload(runner, NAME);
}
