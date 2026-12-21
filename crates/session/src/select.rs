//! Backend selection: the dedicated session when chosen in settings and available, else the
//! fallback (lico fullscreen on the desktop), so console mode always works.

use std::sync::Arc;

use lico_core::services::SessionBackend;

/// Switch method chosen in settings (`[general] switch_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preference {
    DedicatedSession,
    Fallback,
}

/// The chosen backend and whether it replaced an unavailable preferred one.
pub struct Selected {
    pub backend: Arc<dyn SessionBackend>,
    pub fell_back: bool,
}

/// Picks among `dedicated` backends (in order, one per display manager) and `fallback`.
pub fn select(
    preference: Preference,
    dedicated: &[Arc<dyn SessionBackend>],
    fallback: Arc<dyn SessionBackend>,
) -> Selected {
    if preference == Preference::DedicatedSession {
        if let Some(found) = dedicated.iter().find(|b| b.is_available()) {
            return Selected {
                backend: Arc::clone(found),
                fell_back: false,
            };
        }
        return Selected {
            backend: fallback,
            fell_back: true,
        };
    }
    Selected {
        backend: fallback,
        fell_back: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::Mode;
    use lico_core::testing::FakeSession;

    fn fake(available: bool) -> Arc<dyn SessionBackend> {
        let mut s = FakeSession::new(Mode::Desktop);
        s.available = available;
        Arc::new(s)
    }

    #[test]
    fn dedicated_when_available_else_fallback() {
        let fallback = fake(true);
        let got = select(
            Preference::DedicatedSession,
            &[fake(false), fake(true)],
            fallback.clone(),
        );
        assert!(!got.fell_back);
        assert!(!Arc::ptr_eq(&got.backend, &fallback));
        let got = select(
            Preference::DedicatedSession,
            &[fake(false)],
            fallback.clone(),
        );
        assert!(got.fell_back && Arc::ptr_eq(&got.backend, &fallback));
        let got = select(Preference::Fallback, &[fake(true)], fallback.clone());
        assert!(!got.fell_back && Arc::ptr_eq(&got.backend, &fallback));
    }
}
