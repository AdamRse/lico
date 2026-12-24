//! Installing from an archive (`Job::run_archive`): unpacked next to the game's folder, then its
//! files are moved in place and the game added to the library; or, when it holds GOG's
//! installers, these are run. How archives are opened is `ArchiveTools`' business.

use std::fs;
use std::path::Path;

use lico_core::model::native::attr;
use lico_core::model::{LaunchSpec, SourceId};
use lico_core::services::{
    ArchiveGame, DownloadKind, InstallProblem, InstallRequest, InstallState, RemoteError,
    RemoteProblem,
};

use super::files;
use super::follow::Stop;
use super::job::{Job, check_folder, is_free};
use super::watch::Meter;
use crate::builds::tree;

/// Folder of the unpacked files, next to the game's: on the same disk.
const WORK: &str = ".lico-unpack";
/// Room needed per byte of archive: games are often stored almost uncompressed.
const ROOM: u64 = 2;

fn problem(err: RemoteError) -> Stop {
    let problem = match err.problem {
        RemoteProblem::NoUnpacker => InstallProblem::NoUnpacker(err.detail),
        RemoteProblem::NoProgram => InstallProblem::NoExecutable(err.detail.into()),
        _ => InstallProblem::Failed(err.detail),
    };
    problem.into()
}

impl Job<'_> {
    pub(super) fn run_archive(&self) -> Result<InstallState, Stop> {
        let (archive, dir) = (&self.request.installer, &self.request.dir);
        check_folder(dir)?;
        let known = self.parts.games.games()?;
        let folder = dir.to_string_lossy();
        let update = known.iter().any(|g| {
            g.installed
                && g.source == SourceId::NATIVE
                && (g.attribute(attr::NAS_FOLDER) == Some(&folder)
                    || g.attribute(attr::GOG_ID).is_some() && g.install_dir.as_ref() == Some(dir))
        });
        if !update && !is_free(dir) {
            return Err(InstallProblem::FolderInUse.into());
        }
        let bytes = fs::metadata(archive)
            .map_err(|e| InstallProblem::Unreadable(e.to_string()))?
            .len();
        match tree::free_space(dir) {
            Ok(free) if free < bytes * ROOM => {
                return Err(InstallProblem::NoSpace(bytes * ROOM, free).into());
            }
            Ok(_) => {}
            Err(err) => tracing::warn!(%err, "free space unknown"),
        }
        let work = dir.with_file_name(WORK);
        let result = self.unpack_and_add(archive, &work, bytes);
        let mut leftovers = vec![&work];
        let keep = matches!(
            result,
            Ok(_) | Err(Stop::Problem(InstallProblem::NoExecutable(_)))
        );
        if !update && !keep {
            leftovers.push(dir);
        }
        for path in leftovers {
            if let Err(err) = tree::remove(path) {
                tracing::warn!(path = %path.display(), %err, "not removed");
            }
        }
        result
    }

    fn unpack_and_add(
        &self,
        archive: &Path,
        work: &Path,
        bytes: u64,
    ) -> Result<InstallState, Stop> {
        let tools = &self.parts.archives;
        // Left by an installation cut short.
        tree::remove(work)
            .and_then(|()| fs::create_dir_all(work))
            .map_err(|e| InstallProblem::BadFolder(e.to_string()))?;
        let (program, args) = tools.command(archive, work).map_err(problem)?;
        let mut spec = LaunchSpec::new(program);
        spec.args = args;
        let mut meter = Meter::unpacking(work.to_owned(), bytes);
        let mut look = || {
            (self.report)(InstallState::Running {
                title: self.request.title.clone(),
                step: 1,
                steps: 1,
                percent: (meter.fraction() * 100.0).clamp(0.0, 99.0) as u8,
                unpacking: true,
            });
            None
        };
        look();
        let status = self.follow(&spec, &mut look)?;
        if !status.success() {
            let code = status.code.map_or("-".to_owned(), |c| c.to_string());
            let detail = format!("{} (code {code})", spec.program);
            return Err(InstallProblem::BadArchive(detail).into());
        }
        let content = tools.content(work).map_err(problem)?;
        self.check_cancelled()?;

        let request = self.request;
        if let Ok(found) = files::packages(&content, Path::new(""))
            && let Some((_, package)) = found.into_iter().next()
        {
            let job = Job {
                request: &InstallRequest {
                    kind: DownloadKind::Installers,
                    installer: package.installer,
                    addons: package.addons,
                    ..request.clone()
                },
                ..*self
            };
            return job.run_installers();
        }
        let installed = tools
            .add(&ArchiveGame {
                content: &content,
                archive,
                title: &request.title,
                folder: &request.dir,
                runner: Some(&request.runner),
            })
            .map_err(problem)?;
        let game = self.parts.games.game(&installed.game)?;
        Ok(InstallState::Done {
            title: game.map_or_else(|| request.title.clone(), |g| g.title),
            failed: Vec::new(),
            programs: Some(installed),
        })
    }
}
