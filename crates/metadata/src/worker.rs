//! Metadata worker: one background thread (`lico-metadata`) resolving artwork for the UIs.
//! For a library it first sends what is already on disk (fast, one batch), then downloads and
//! asks online sources game by game. Blocks on its channel when idle and ends when every
//! `MetadataWorker` handle is dropped (no polling, no work when idle). Gamepad support comes last.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use lico_core::model::{Game, GameArt, GameId, SourceId};
use tracing::{info, warn};

use crate::gamepad::GamepadLookup;
use crate::resolver::Resolver;

/// Receives the artwork found (in batches).
pub type ArtSink = Box<dyn Fn(Vec<GameArt>) + Send>;

/// Work asked to the thread.
#[derive(Debug, Clone)]
enum Request {
    /// Whole library (at start).
    Library(Vec<Game>),
    /// One game whose artwork may have changed (user override).
    Game(GameId),
}

/// Handle of the worker thread.
#[derive(Debug, Clone)]
pub struct MetadataWorker {
    sender: Sender<Request>,
}

/// Games resolved before the first batch is sent, so covers appear progressively on big libraries.
const BATCH: usize = 24;

impl MetadataWorker {
    /// Starts the thread; `sink` is called from it with each batch. `gamepads` also looks up
    /// gamepad support (`None` = off); a game whose support changed is sent as `game_changed`.
    pub fn spawn(resolver: Arc<Resolver>, gamepads: Option<GamepadLookup>, sink: ArtSink) -> Self {
        let (sender, requests) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("lico-metadata".into())
            .spawn(move || run(&resolver, gamepads.as_ref(), &requests, &sink));
        if let Err(err) = started {
            warn!(%err, "cannot start the metadata thread: no artwork this run");
        }
        Self { sender }
    }

    /// Resolves artwork for every game of `games`.
    pub fn library(&self, games: Vec<Game>) {
        let _ = self.sender.send(Request::Library(games));
    }

    /// Resolves one game again (after the user changed its artwork).
    pub fn game(&self, id: GameId) {
        let _ = self.sender.send(Request::Game(id));
    }
}

fn run(
    resolver: &Resolver,
    gamepads: Option<&GamepadLookup>,
    requests: &Receiver<Request>,
    sink: &ArtSink,
) {
    while let Ok(request) = requests.recv() {
        match request {
            Request::Library(games) => {
                library(resolver, &games, sink);
                if let Some(gamepads) = gamepads {
                    gamepads.run(&games, |game| {
                        let (mut art, _) = resolver.known(game, false);
                        art.game_changed = true;
                        sink(vec![art]);
                    });
                }
            }
            Request::Game(id) => match resolver.games.game(&id) {
                Ok(Some(game)) => sink(vec![resolver.lookup(&game)]),
                Ok(None) => {}
                Err(err) => warn!(game = %id, %err, "cannot read game"),
            },
        }
    }
}

/// Looks up the store-less games of `games` that need it, one by one, and keeps their images on
/// the disk; `found` is told of each game with something new. Blocks (desktop thread).
pub fn look_up_storeless(resolver: &Resolver, games: &[Game], found: impl Fn(&GameId)) {
    for game in games.iter().filter(|g| g.source == SourceId::NATIVE) {
        let (_, not_downloaded) = resolver.known(game, false);
        if !not_downloaded && !resolver.needs_lookup(game) {
            continue;
        }
        let art = resolver.lookup(game);
        if art.cover.is_some() || art.hero.is_some() || art.game_changed {
            found(&game.id);
        }
    }
}

fn library(resolver: &Resolver, games: &[Game], sink: &ArtSink) {
    let mut later = Vec::new();
    let mut batch = Vec::new();
    for game in games {
        let (art, skipped) = resolver.known(game, false);
        if art.cover.is_some() || art.hero.is_some() {
            batch.push(art);
        }
        if skipped || resolver.needs_lookup(game) {
            later.push(game);
        }
        if batch.len() >= BATCH {
            sink(std::mem::take(&mut batch));
        }
    }
    if !batch.is_empty() {
        sink(batch);
    }
    info!(
        games = games.len(),
        online = later.len(),
        "artwork on disk sent; fetching the rest"
    );
    for game in later {
        let art = resolver.lookup(game);
        if art.cover.is_some() || art.hero.is_some() || art.game_changed {
            sink(vec![art]);
        }
    }
}
