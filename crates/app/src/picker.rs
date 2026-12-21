//! Desktop file dialog through `kdialog` (KDE) or `zenity` (GNOME and others), whichever is
//! installed. Runs blocking: `ui-desktop` calls it from a worker thread.

use std::path::{Path, PathBuf};
use std::process::Command;

use ui_desktop::FilePicker;

pub struct DialogPicker;

impl FilePicker for DialogPicker {
    fn pick(
        &self,
        title: &str,
        directory: bool,
        start: Option<&Path>,
    ) -> Result<Option<PathBuf>, String> {
        // Without a current value, start in the home folder.
        let start = start.map_or_else(
            || std::env::var("HOME").unwrap_or_else(|_| "/".into()),
            |p| p.to_string_lossy().into_owned(),
        );
        let mut kdialog = Command::new("kdialog");
        kdialog
            .arg("--title")
            .arg(title)
            .arg(if directory {
                "--getexistingdirectory"
            } else {
                "--getopenfilename"
            })
            .arg(&start);
        let mut zenity = Command::new("zenity");
        zenity
            .arg("--file-selection")
            .arg(format!("--title={title}"));
        if directory {
            zenity.arg("--directory");
        }
        zenity.arg(format!("--filename={start}/"));
        for mut command in [kdialog, zenity] {
            match command.output() {
                // Both tools exit with 1 when the user cancels.
                Ok(out) if out.status.success() => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    let path = text.trim_end_matches(['\n', '\r']);
                    return Ok((!path.is_empty()).then(|| PathBuf::from(path)));
                }
                Ok(_) => return Ok(None),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.to_string()),
            }
        }
        Err("neither kdialog nor zenity is installed".into())
    }
}
