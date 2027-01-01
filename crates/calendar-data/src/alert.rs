//! When the user is told about an event.

use std::fmt;
use std::str::FromStr;

use crate::DataError;

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;

/// How the user is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// On their devices.
    Notification,
    /// By an email from the service.
    Email,
}

/// An alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alert {
    /// How.
    pub by: By,
    /// How many minutes before the start. An event of whole days starts at
    /// midnight, so 9 in the morning of the day is -540.
    pub before: i64,
}

impl Alert {
    /// A notification so many minutes before.
    #[must_use]
    pub fn notification(before: i64) -> Self {
        Self {
            by: By::Notification,
            before,
        }
    }

    /// As files write it, such as `-PT15M`.
    #[must_use]
    pub fn trigger(self) -> String {
        let minutes = self.before.abs();
        let sign = if self.before > 0 { "-" } else { "" };
        if minutes == 0 {
            return "PT0S".to_owned();
        }
        if minutes % WEEK == 0 {
            return format!("{sign}P{}W", minutes / WEEK);
        }
        // Proton takes only one unit for an alert to an event with a time.
        if minutes % DAY == 0 {
            return format!("{sign}P{}D", minutes / DAY);
        }
        let (days, hours, rest) = (minutes / DAY, minutes % DAY / HOUR, minutes % HOUR);
        let part = |count: i64, unit: char| match count {
            0 => String::new(),
            count => format!("{count}{unit}"),
        };
        let (days, hours, rest) = (part(days, 'D'), part(hours, 'H'), part(rest, 'M'));
        format!("{sign}P{days}T{hours}{rest}")
    }

    /// The same as [`Self::trigger`], in a single unit.
    #[must_use]
    pub fn trigger_in_one_unit(self) -> String {
        let minutes = self.before.abs();
        let sign = if self.before > 0 { "-" } else { "" };
        match minutes {
            0 => self.trigger(),
            _ if minutes % DAY == 0 => self.trigger(),
            _ if minutes % HOUR == 0 => format!("{sign}PT{}H", minutes / HOUR),
            _ => format!("{sign}PT{minutes}M"),
        }
    }
}

/// Reads a trigger such as `-P1DT12H` as minutes before.
pub(crate) fn minutes_before(trigger: &str) -> Result<i64, DataError> {
    let bad = || DataError::bad("alert", trigger);
    let text = trigger.trim();
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (1, rest),
        None => (-1, text.strip_prefix('+').unwrap_or(text)),
    };
    let rest = rest.strip_prefix('P').ok_or_else(bad)?;
    let (mut seconds, mut number, mut in_time) = (0_i64, String::new(), false);
    for letter in rest.chars() {
        let unit = match letter {
            '0'..='9' => {
                number.push(letter);
                continue;
            }
            'T' => {
                in_time = true;
                continue;
            }
            'W' => WEEK * 60,
            'D' => DAY * 60,
            'H' => HOUR * 60,
            'M' if in_time => 60,
            'S' => 1,
            _ => return Err(bad()),
        };
        let amount: i64 = number.parse().map_err(|_| bad())?;
        seconds = amount
            .checked_mul(unit)
            .and_then(|more| seconds.checked_add(more))
            .ok_or_else(bad)?;
        number.clear();
    }
    if !number.is_empty() {
        return Err(bad());
    }
    Ok(sign * (seconds / 60))
}

impl FromStr for Alert {
    type Err = DataError;

    /// Reads a trigger as a notification.
    fn from_str(trigger: &str) -> Result<Self, DataError> {
        minutes_before(trigger).map(Self::notification)
    }
}

impl fmt::Display for Alert {
    /// For the user, such as "15 minutes before".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let minutes = self.before.abs();
        if minutes == 0 {
            return f.write_str("At the start");
        }
        let mut parts = Vec::new();
        let mut rest = minutes;
        for (size, name) in [(WEEK, "week"), (DAY, "day"), (HOUR, "hour"), (1, "minute")] {
            let amount = rest / size;
            rest %= size;
            if amount > 0 {
                let s = if amount == 1 { "" } else { "s" };
                parts.push(format!("{amount} {name}{s}"));
            }
        }
        let side = if self.before > 0 { "before" } else { "after" };
        write!(f, "{} {side}", parts.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_are_written_as_they_are_read() {
        for (trigger, before, words) in [
            ("-PT15M", 15, "15 minutes before"),
            ("PT0S", 0, "At the start"),
            ("-P1D", 1440, "1 day before"),
            ("-P2W", 2 * WEEK, "2 weeks before"),
            ("-PT15H", 900, "15 hours before"),
            ("-P1DT15H", 2340, "1 day 15 hours before"),
            ("PT9H", -540, "9 hours after"),
        ] {
            let alert: Alert = trigger.parse().expect("works");
            assert_eq!(alert.before, before, "{trigger}");
            assert_eq!(alert.trigger(), trigger);
            assert_eq!(alert.to_string(), words);
        }
        assert_eq!(Alert::notification(90).trigger_in_one_unit(), "-PT90M");
        assert_eq!(Alert::notification(2340).trigger_in_one_unit(), "-PT39H");
    }

    #[test]
    fn a_damaged_trigger_gives_an_error() {
        for bad in [
            "",
            "15",
            "P",
            "-P5",
            "-P1M",
            "PT99999999999999999999H",
            "PT9999999999999999H",
        ] {
            // `P` alone is no time at all, which some programs write.
            assert_eq!(minutes_before(bad).is_err(), bad != "P", "{bad}");
        }
    }
}
