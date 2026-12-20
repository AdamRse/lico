//! `LibraryScanner`: lists the games of one source (installed or owned).

use crate::error::CoreResult;
use crate::model::Game;

use super::Sourced;

/// Discovers the games of the source returned by `Sourced::source`.
pub trait LibraryScanner: Sourced + Send + Sync {
    /// Full scan; games carry their automatic labels (`LabelSet::set_auto`).
    fn scan(&self) -> CoreResult<Vec<Game>>;
}
