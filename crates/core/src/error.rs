//! Error type shared by the domain model and the service traits (`CoreError`).
//! Adapter crates wrap their own failures with `CoreError::backend`.
//! Must not depend on any concrete backend error type.

use std::error::Error as StdError;

use crate::model::SourceId;

/// Boxed error from an adapter (I/O, parsing, external tool...).
pub type BoxError = Box<dyn StdError + Send + Sync + 'static>;

/// Result alias used across `core` and the service traits.
pub type CoreResult<T> = Result<T, CoreError>;

/// Errors of the domain and of service implementations.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// A command template is malformed or uses an unknown placeholder.
    #[error("invalid command template: {0}")]
    Template(#[from] TemplateError),
    /// No implementation registered for this source.
    #[error("no implementation registered for source `{0}`")]
    UnknownSource(SourceId),
    /// An implementation for this source is already registered.
    #[error("an implementation for source `{0}` is already registered")]
    DuplicateSource(SourceId),
    /// The game cannot be handled by this implementation (missing data, wrong source...).
    #[error("game `{game}` is not supported: {reason}")]
    Unsupported { game: String, reason: String },
    /// Failure inside an adapter (external tool, filesystem, network...).
    #[error("{context}")]
    Backend {
        context: String,
        #[source]
        source: BoxError,
    },
}

impl CoreError {
    /// Wraps an adapter error with a human-readable context.
    pub fn backend(context: impl Into<String>, source: impl Into<BoxError>) -> Self {
        Self::Backend {
            context: context.into(),
            source: source.into(),
        }
    }
}

/// Errors found while parsing or rendering a command template.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("placeholder `{{{0}}}` has no value")]
    UnknownPlaceholder(String),
    #[error("unclosed `{{` in `{0}`")]
    Unclosed(String),
    #[error("unmatched `}}` in `{0}`")]
    Unmatched(String),
    #[error("empty placeholder `{{}}` in `{0}`")]
    EmptyPlaceholder(String),
    #[error("the program is empty")]
    EmptyProgram,
}
