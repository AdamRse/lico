//! Mock implementations of every service trait, for tests of `core` and other crates
//! (enable feature `testing` in `[dev-dependencies]`). In-memory only, no I/O.
//! Mocks record calls behind a `Mutex` so tests can assert on them.

mod control;
mod install;
mod profiles;
mod proton;
mod repos;
mod sources;
mod system;

pub use control::{FakeGameControl, FakePower};
pub use install::{FakeBackup, FakeInstall};
pub use profiles::MemoryProfiles;
pub use proton::FakeProton;
pub use repos::MemoryRepos;
pub use sources::{FakeLauncher, StaticMetadata, StaticSaveLocator, StaticScanner};
pub use system::{FakeControl, FakeProcess, FakeSession, FixedClock, RecordingRunner};

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locks ignoring poisoning: a panicking test must not cascade into unrelated assertions.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
