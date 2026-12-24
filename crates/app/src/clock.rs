//! Wall-clock helpers. Times are stored as unix milliseconds.

use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Local, TimeZone};

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// `m:ss`, or `h:mm:ss` from one hour up. Negative values keep their minus sign.
pub fn clock(ms: i64) -> String {
    let secs = ms.abs() / 1000;
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    let body = if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") };
    if ms < 0 { format!("−{body}") } else { body }
}

/// `20261223-180530`: sorts by time and is safe in a file name.
pub fn stamp(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map_or_else(|| "sin-fecha".to_string(), |t| t.format("%Y%m%d-%H%M%S").to_string())
}

/// Local date and time for history lists, e.g. `23/12/2026 18:05`.
pub fn date_time(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map_or_else(String::new, |t| t.format("%d/%m/%Y %H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_clocks() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(59_999), "0:59");
        assert_eq!(clock(90 * 60_000), "1:30:00");
        assert_eq!(clock(-65_000), "−1:05");
    }
}
