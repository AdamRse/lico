//! Loads and unloads small KWin scripts (D-Bus `org.kde.KWin /Scripting`, called with `gdbus`).
//! Shared by everything that asks KWin about windows (`kwin`, `fullscreen`, `setup::placement`);
//! holds no window rule itself.

use std::path::Path;

use crate::dedicated::Runner;

const GDBUS: &str = "gdbus";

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
    runner
        .run(GDBUS, &all)
        .map_err(|e| format!("KWin script call {method} failed: {e}"))
}

/// Loads and starts `script` under `name`, replacing one left loaded under that name (crash).
/// Its file is written to `dir` and removed once read.
pub fn load(runner: &dyn Runner, dir: &Path, name: &str, script: &str) -> Result<(), String> {
    let file = dir.join(format!("{name}.js"));
    std::fs::write(&file, script)
        .map_err(|e| format!("cannot write the KWin script {}: {e}", file.display()))?;
    unload(runner, name);
    let result = call(runner, "loadScript", &[&file.to_string_lossy(), name])
        .and_then(|()| call(runner, "start", &[]));
    let _ = std::fs::remove_file(&file);
    result
}

/// Unloads the script; nothing happens if it is not loaded.
pub fn unload(runner: &dyn Runner, name: &str) {
    let _ = call(runner, "unloadScript", &[name]);
}
