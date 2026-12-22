//! File dialogs: the `FilePicker` trait (implemented by the app) and `pick_path`, which runs it
//! on a thread so the window stays responsive, then gives the answer back on the UI thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use slint::ComponentHandle;

use crate::generated::DesktopWindow;

/// Opens the desktop's file dialog.
pub trait FilePicker: Send + Sync {
    /// `Ok(None)` = cancelled; `Err` = no dialog program available.
    fn pick(
        &self,
        title: &str,
        directory: bool,
        start: Option<&Path>,
    ) -> Result<Option<PathBuf>, String>;
}

/// Asks for a file (or a folder when `directory`), then calls `done` on the UI thread with the
/// path, or the error when no dialog program is available. Cancelled: `done` is not called.
pub fn pick_path(
    ui: &DesktopWindow,
    picker: &Arc<dyn FilePicker>,
    title: &str,
    directory: bool,
    start: Option<PathBuf>,
    done: impl FnOnce(&DesktopWindow, Result<PathBuf, String>) + Send + 'static,
) {
    let (picker, title, weak) = (Arc::clone(picker), title.to_owned(), ui.as_weak());
    let spawned = std::thread::Builder::new()
        .name("lico-file-dialog".into())
        .spawn(move || {
            let Some(answer) = picker.pick(&title, directory, start.as_deref()).transpose() else {
                return;
            };
            if let Err(err) = &answer {
                tracing::warn!(err, "no file dialog");
            }
            let _ = weak.upgrade_in_event_loop(move |ui| done(&ui, answer));
        });
    if let Err(err) = spawned {
        tracing::error!(%err, "cannot open the file dialog");
    }
}

/// Folder a dialog opens in for the path typed in a field: itself if it is a folder, else its
/// parent; `None` unless it is absolute.
pub fn start_dir(typed: &str) -> Option<PathBuf> {
    let path = Path::new(typed.trim());
    if !path.is_absolute() {
        return None;
    }
    Some(if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent().unwrap_or(path).to_path_buf()
    })
}
