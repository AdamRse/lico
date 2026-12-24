//! Installing from an archive (`Job::run_archive`): unpacked next to the game's folder, then its
//! files are moved in place and the game added to the library; or, when it holds GOG's
//! installers or another one, these are run. How archives are opened is `ArchiveTools`' business.

use std::fs;
use std::path::Path;

use lico_core::model::native::attr;
use lico_core::model::{Game, LaunchSpec, NativeGame, RunnerKind};
use lico_core::services::{
    ArchiveGame, DownloadKind, InstallProblem, InstallRequest, InstallState, InstallWork,
    RemoteError, RemoteProblem, edit_game,
};

use super::files;
use super::follow::Stop;
use super::job::{Job, check_folder, is_free};
use super::program::{self, Nature};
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
    pub(super) fn run_archive(&self, base: Option<&Game>) -> Result<InstallState, Stop> {
        let (archive, dir) = (&self.request.installer, &self.request.dir);
        check_folder(dir)?;
        if !is_free(dir) {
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
        let result = self.unpack_and_add(archive, &work, bytes, base);
        let mut leftovers = vec![&work];
        let no_program = matches!(result, Err(Stop::Problem(InstallProblem::NoExecutable(_))));
        if result.is_err() && !(no_program && base.is_none()) {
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
        base: Option<&Game>,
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
                work: InstallWork::Unpacking,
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
            return job.run_installers(base);
        }
        // Another installer, with nothing to play next to it.
        let programs = tools.programs(&content, &request.title);
        if let Some(first) = programs.first().map(|p| content.join(p))
            && program::nature(&first).is_some_and(|n| n != Nature::Game)
        {
            return self.run_setup(&first, base);
        }
        let installed = tools
            .add(&ArchiveGame {
                content: &content,
                archive,
                title: &request.title,
                folder: &request.dir,
                runner: Some(&request.runner),
                game: base.map(|g| &g.id),
            })
            .map_err(problem)?;
        let game = edit_game(self.parts.games.as_ref(), &installed.game, |g| {
            // It may have been another game's files, or another build's.
            g.attributes.remove(attr::IN_PLACE);
            let mut native = NativeGame::from_game(g);
            if native.runner != RunnerKind::Native && request.runner.kind != RunnerKind::Native {
                native.runner = request.runner.kind;
                native.runner_path = Some(request.runner.path.to_string_lossy().into_owned());
                native.apply_to(g);
            }
        })?;
        Ok(InstallState::Done {
            game: installed.game.clone(),
            title: game.map_or_else(|| request.title.clone(), |g| g.title),
            failed: Vec::new(),
            programs: Some(installed),
        })
    }
}
