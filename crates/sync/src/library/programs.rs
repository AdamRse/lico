//! Looks in a folder just copied for the files that can be started (`find`: Windows programs,
//! scripts, AppImages, Linux programs) and makes one startable. Their order is core's rule.

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use lico_core::model::programs::{Candidate, is_windows, likely_programs};

use crate::local::stamps;

/// Whether a file is a Linux program (not a library).
fn is_linux(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let lower = name.to_lowercase();
    if lower.ends_with(".sh") || lower.ends_with(".appimage") {
        return true;
    }
    let plain = !lower.contains('.') || lower.ends_with(".x86_64") || lower.ends_with(".x86");
    let mut magic = [0; 4];
    plain
        && File::open(path).is_ok_and(|mut f| f.read_exact(&mut magic).is_ok())
        && magic == *b"\x7fELF"
}

/// Programs of `folder` that may start `title`, the likeliest first (paths inside it).
pub fn find(folder: &Path, title: &str) -> io::Result<Vec<PathBuf>> {
    let files = stamps(folder)?;
    let candidates = files
        .into_iter()
        .filter(|f| is_windows(&f.path) || is_linux(&folder.join(&f.path)))
        .map(|f| Candidate {
            path: f.path,
            size: f.size,
        })
        .collect();
    Ok(likely_programs(title, candidates))
}

/// Gives a program the right to be run: archives and NAS often lose it.
pub fn allow_run(program: &Path) -> io::Result<()> {
    let mode = fs::metadata(program)?.permissions().mode();
    if is_windows(program) || mode & 0o100 != 0 {
        return Ok(());
    }
    fs::set_permissions(program, fs::Permissions::from_mode(mode | 0o755))
}
