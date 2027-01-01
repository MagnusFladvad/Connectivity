//! Sizes and times as people read them, the same in every app.

use chrono::{DateTime, Local};

/// A time (Unix) in the user's time zone. Empty if there is no such time.
#[must_use]
pub fn time(unix: impl TryInto<i64>) -> String {
    local(unix)
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

/// The same with the seconds, where a minute isn't enough to tell two apart.
#[must_use]
pub fn time_with_seconds(unix: impl TryInto<i64>) -> String {
    local(unix)
        .map(|time| time.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// The day of a time (Unix) in the user's time zone.
#[must_use]
pub fn day(unix: impl TryInto<i64>) -> String {
    local(unix)
        .map(|time| time.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn local(unix: impl TryInto<i64>) -> Option<DateTime<Local>> {
    let time = DateTime::from_timestamp(unix.try_into().ok()?, 0)?;
    Some(time.with_timezone(&Local))
}

/// A size in the units people know.
#[must_use]
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    #[expect(clippy::cast_precision_loss, reason = "one decimal is shown")]
    let mut amount = bytes as f64;
    let mut unit = 0;
    while amount >= 1000.0 && unit < UNITS.len() - 1 {
        amount /= 1000.0;
        unit += 1;
    }
    if bytes == 1 {
        "1 byte".to_owned()
    } else if unit == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{amount:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_times_are_readable() {
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(1_500_000_000), "1.5 GB");
        assert_eq!(size(u64::MAX), "18446744.1 TB");
        assert_eq!(time(1_760_000_000_i64).len(), "2025-10-09 08:53".len());
        assert!(time(1_760_000_000_u64).starts_with(&day(1_760_000_000_i64)));
        assert_eq!(time(u64::MAX), "");
    }
}
