//! Domain model (Game, Source, Label, LaunchSpec...), service traits and business rules.
//! Must not contain UI code nor do I/O with external tools: adapters implement the traits
//! of `services`; mocks for tests live in `testing` (feature `testing`).

pub mod error;
pub mod model;
pub mod services;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use error::{CoreError, CoreResult, TemplateError};
