//! Calendar dates (UTC) without a date crate: `Date` of a `SystemTime`, and reading the
//! timestamps of web APIs (`2026-12-14T20:09:00Z`).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A day of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

impl Date {
    /// The UTC day of `time` (times before 1970 give 1970-01-01).
    pub fn of(time: SystemTime) -> Self {
        let secs = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // Days → civil date, counting years from March so the leap day comes last.
        let days = i64::try_from(secs / 86_400).unwrap_or(0) + 719_468;
        let era = days / 146_097;
        let of_era = days % 146_097;
        let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let shifted = (5 * of_year + 2) / 153;
        let month = if shifted < 10 {
            shifted + 3
        } else {
            shifted - 9
        };
        Self {
            year: year + era * 400 + i64::from(month <= 2),
            month,
            day: of_year - (153 * shifted + 2) / 5 + 1,
        }
    }

    /// Days since 1970-01-01.
    fn days(self) -> i64 {
        let year = if self.month <= 2 {
            self.year - 1
        } else {
            self.year
        };
        let era = year.div_euclid(400);
        let of_era_year = year.rem_euclid(400);
        let shifted = (self.month + 9) % 12;
        let of_year = (153 * shifted + 2) / 5 + self.day - 1;
        era * 146_097 + of_era_year * 365 + of_era_year / 4 - of_era_year / 100 + of_year - 719_468
    }
}

/// Reads `YYYY-MM-DDTHH:MM:SSZ`; `None` for anything else.
pub fn parse_utc(text: &str) -> Option<SystemTime> {
    let (date, time) = text.trim().strip_suffix('Z')?.split_once('T')?;
    let numbers = |text: &str, separator: char| -> Option<[i64; 3]> {
        let parts: Vec<i64> = text
            .split(separator)
            .map(|p| p.parse().ok())
            .collect::<Option<_>>()?;
        parts.try_into().ok()
    };
    let [year, month, day] = numbers(date, '-')?;
    let [hours, minutes, seconds] = numbers(time, ':')?;
    let valid = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (0..24).contains(&hours)
        && (0..60).contains(&minutes)
        && (0..=60).contains(&seconds);
    let secs = Date { year, month, day }.days() * 86_400 + hours * 3_600 + minutes * 60 + seconds;
    valid
        .then(|| u64::try_from(secs).ok())
        .flatten()
        .map(|s| UNIX_EPOCH + Duration::from_secs(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_timestamps_and_gives_their_day() {
        for (text, secs) in [
            ("1970-01-01T00:00:00Z", 0),
            ("2000-02-29T00:00:00Z", 951_782_400),
            ("2026-03-23T03:55:11Z", 1_774_238_111),
            ("2026-12-31T23:59:59Z", 1_798_761_599),
        ] {
            let time = parse_utc(text).unwrap();
            assert_eq!(time, UNIX_EPOCH + Duration::from_secs(secs), "{text}");
            let d = Date::of(time);
            assert_eq!(
                format!("{:04}-{:02}-{:02}", d.year, d.month, d.day),
                text[..10]
            );
        }
    }

    #[test]
    fn refuses_anything_else() {
        for bad in ["", "2026-12-14", "2026-13-01T00:00:00Z", "x-1-1T0:0:0Z"] {
            assert_eq!(parse_utc(bad), None, "{bad}");
        }
    }
}
