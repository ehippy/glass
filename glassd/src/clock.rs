//! Time, in one place: wall-clock milliseconds for expiries, and local time (the system time
//! zone) for what she says and the turn log.

use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// Local time formatted with strftime (`%-I:%M %p`, `%A, %B %-d`, `%H:%M`, ...).
pub fn local(format: &str) -> String {
    jiff::Zoned::now().strftime(format).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_date_did() {
        let t = jiff::civil::date(2026, 10, 4).at(7, 5, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).unwrap();
        assert_eq!(t.strftime("%-I:%M %p").to_string(), "7:05 AM");
        assert_eq!(t.strftime("%A, %B %-d").to_string(), "Sunday, October 4");
        assert_eq!(t.strftime("%H:%M").to_string(), "07:05");
        assert!(local("%Y").len() == 4);
    }
}
