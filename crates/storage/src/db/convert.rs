//! Conversions between domain values and SQLite columns (times, enums, errors).
//! Must not run queries.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lico_core::CoreError;
use lico_core::model::{ArtworkKind, LabelKind};

/// Wraps a SQLite error into the core error type with `context`.
pub fn db_err(context: &'static str) -> impl FnOnce(rusqlite::Error) -> CoreError {
    move |e| CoreError::backend(format!("database: {context}"), e)
}

/// Unix milliseconds (negative before 1970).
pub fn to_millis(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

/// Inverse of `to_millis`.
pub fn from_millis(ms: i64) -> SystemTime {
    let d = Duration::from_millis(ms.unsigned_abs());
    if ms >= 0 {
        UNIX_EPOCH + d
    } else {
        UNIX_EPOCH - d
    }
}

pub fn artwork_kind_str(kind: ArtworkKind) -> &'static str {
    match kind {
        ArtworkKind::Cover => "cover",
        ArtworkKind::Hero => "hero",
        ArtworkKind::Logo => "logo",
        ArtworkKind::Icon => "icon",
    }
}

/// `None` for kinds written by a newer lico (the row is then ignored).
pub fn artwork_kind(s: &str) -> Option<ArtworkKind> {
    Some(match s {
        "cover" => ArtworkKind::Cover,
        "hero" => ArtworkKind::Hero,
        "logo" => ArtworkKind::Logo,
        "icon" => ArtworkKind::Icon,
        _ => return None,
    })
}

pub fn label_kind_str(kind: LabelKind) -> &'static str {
    match kind {
        LabelKind::Auto => "auto",
        LabelKind::Manual => "manual",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn millis_round_trip() {
        for ms in [0, 1, 1_700_000_000_123, -5_000] {
            assert_eq!(to_millis(from_millis(ms)), ms);
        }
    }

    #[test]
    fn artwork_kinds_round_trip() {
        for kind in [
            ArtworkKind::Cover,
            ArtworkKind::Hero,
            ArtworkKind::Logo,
            ArtworkKind::Icon,
        ] {
            assert_eq!(artwork_kind(artwork_kind_str(kind)), Some(kind));
        }
        assert_eq!(artwork_kind("banner"), None);
    }
}
