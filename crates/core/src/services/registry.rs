//! `Registry`: implementations keyed by `SourceId` (strategy + registry pattern).
//! Adding a source = implementing the trait and calling `register` at wiring time in `app`.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::error::{CoreError, CoreResult};
use crate::model::SourceId;

/// An implementation bound to one source.
pub trait Sourced {
    /// The source this implementation handles.
    fn source(&self) -> SourceId;
}

/// Implementations of a trait (`dyn Launcher`, `dyn LibraryScanner`...) indexed by source.
pub struct Registry<T: ?Sized> {
    items: BTreeMap<SourceId, Arc<T>>,
}

impl<T: ?Sized + Sourced> Registry<T> {
    /// Empty registry.
    pub fn new() -> Self {
        Self {
            items: BTreeMap::new(),
        }
    }

    /// Adds an implementation; fails if its source is already registered.
    pub fn register(&mut self, item: Arc<T>) -> CoreResult<()> {
        let source = item.source();
        if self.items.contains_key(&source) {
            return Err(CoreError::DuplicateSource(source));
        }
        self.items.insert(source, item);
        Ok(())
    }

    /// The implementation for `source`.
    pub fn get(&self, source: &SourceId) -> CoreResult<Arc<T>> {
        self.items
            .get(source)
            .cloned()
            .ok_or_else(|| CoreError::UnknownSource(source.clone()))
    }

    /// Registered implementations, sorted by source id.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<T>> {
        self.items.values()
    }

    /// Registered source ids, sorted.
    pub fn sources(&self) -> impl Iterator<Item = &SourceId> {
        self.items.keys()
    }
}

impl<T: ?Sized + Sourced> Default for Registry<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    trait Named: Sourced + Send + Sync {
        fn name(&self) -> &'static str;
    }

    struct Impl(&'static str, SourceId);
    impl Sourced for Impl {
        fn source(&self) -> SourceId {
            self.1.clone()
        }
    }
    impl Named for Impl {
        fn name(&self) -> &'static str {
            self.0
        }
    }

    #[test]
    fn registers_and_finds_by_source() {
        let mut reg: Registry<dyn Named> = Registry::new();
        reg.register(Arc::new(Impl("steam impl", SourceId::STEAM)))
            .unwrap();
        reg.register(Arc::new(Impl("heroic impl", SourceId::HEROIC)))
            .unwrap();
        assert_eq!(reg.get(&SourceId::STEAM).unwrap().name(), "steam impl");
        let ids: Vec<_> = reg.sources().map(SourceId::as_str).collect();
        assert_eq!(ids, vec!["heroic", "steam"]);
    }

    #[test]
    fn rejects_duplicates_and_unknown_sources() {
        let mut reg: Registry<dyn Named> = Registry::new();
        reg.register(Arc::new(Impl("a", SourceId::STEAM))).unwrap();
        let dup = reg.register(Arc::new(Impl("b", SourceId::STEAM)));
        assert!(matches!(dup, Err(CoreError::DuplicateSource(s)) if s == SourceId::STEAM));
        let missing = reg.get(&SourceId::NATIVE);
        assert!(matches!(missing, Err(CoreError::UnknownSource(s)) if s == SourceId::NATIVE));
    }
}
