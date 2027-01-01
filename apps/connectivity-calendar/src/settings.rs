//! How the user wants to see their calendars on this computer.

use std::path::Path;

use calendar_data::Tz;
use chrono::{Datelike, Duration, Months, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

/// How much is shown at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum View {
    Day,
    ThreeDays,
    WorkWeek,
    Week,
    #[default]
    Month,
}

impl View {
    /// Every view.
    pub const ALL: [Self; 5] = [
        Self::Day,
        Self::ThreeDays,
        Self::WorkWeek,
        Self::Week,
        Self::Month,
    ];

    /// Its name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::ThreeDays => "3 days",
            Self::WorkWeek => "Work week",
            Self::Week => "Week",
            Self::Month => "Month",
        }
    }

    /// The first and the last day shown around `day`.
    #[must_use]
    pub fn days(self, day: NaiveDate, starts: Weekday) -> (NaiveDate, NaiveDate) {
        match self {
            Self::Day => (day, day),
            Self::ThreeDays => (day, day + Duration::days(2)),
            Self::WorkWeek => {
                // The Monday of the week as the user sees it.
                let first = week_start(week_start(day, starts) + Duration::days(6), Weekday::Mon);
                (first, first + Duration::days(4))
            }
            Self::Week => {
                let first = week_start(day, starts);
                (first, first + Duration::days(6))
            }
            Self::Month => {
                let first = day.with_day(1).unwrap_or(day);
                let last = first + Months::new(1) - Duration::days(1);
                let end = week_start(last, starts) + Duration::days(6);
                (week_start(first, starts), end)
            }
        }
    }

    /// The day to show for the next ones, or for those before.
    #[must_use]
    pub fn turn(self, day: NaiveDate, forward: bool) -> NaiveDate {
        let sign = if forward { 1 } else { -1 };
        let turned = match self {
            Self::Day => day.checked_add_signed(Duration::days(sign)),
            Self::ThreeDays => day.checked_add_signed(Duration::days(3 * sign)),
            Self::WorkWeek | Self::Week => day.checked_add_signed(Duration::days(7 * sign)),
            Self::Month if forward => day.checked_add_months(Months::new(1)),
            Self::Month => day.checked_sub_months(Months::new(1)),
        };
        turned.unwrap_or(day)
    }
}

fn week_start(day: NaiveDate, starts: Weekday) -> NaiveDate {
    day - Duration::days(i64::from(day.weekday().days_since(starts)))
}

/// The user's choices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// What the app opens in.
    pub opens_in: View,
    /// The first day of the week: Monday, Saturday or Sunday.
    pub week_starts: Weekday,
    /// Whether the month shows week numbers.
    pub week_numbers: bool,
    /// The time zone everything is shown in. `None` for this computer's.
    pub zone: Option<String>,
    /// Another time zone, whose hours are beside those of a day.
    pub second_zone: Option<String>,
    /// Whether single keys do something.
    pub shortcuts: bool,
    /// The IDs of the accounts whose calendars are folded away.
    pub folded: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            opens_in: View::Month,
            week_starts: Weekday::Mon,
            week_numbers: true,
            zone: None,
            second_zone: None,
            shortcuts: true,
            folded: Vec::new(),
        }
    }
}

const FILE: &str = "settings.json";

impl Settings {
    /// The choices stored in a folder. Without any: the usual.
    #[must_use]
    pub fn read(folder: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(folder.join(FILE)) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|error| {
            tracing::warn!(%error, "can't read the settings");
            Self::default()
        })
    }

    /// Stores the choices in a folder.
    pub fn write(&self, folder: &Path) -> std::io::Result<()> {
        let text = serde_json::to_vec_pretty(self)?;
        crate::files::write_private(&folder.join(FILE), &text)
    }

    /// The time zone everything is shown in.
    #[must_use]
    pub fn zone(&self) -> Tz {
        let chosen = self.zone.as_deref().and_then(calendar_data::zone);
        chosen.unwrap_or_else(local_zone)
    }

    /// The other time zone the user wants to see.
    #[must_use]
    pub fn second_zone(&self) -> Option<Tz> {
        self.second_zone.as_deref().and_then(calendar_data::zone)
    }
}

/// The time zone of this program: `TZ`, as other programs read it, or else the
/// computer's own.
#[must_use]
pub fn local_zone() -> Tz {
    let named = std::env::var("TZ").ok();
    let named = named.and_then(|name| calendar_data::zone(name.trim_start_matches(':')));
    named
        .or_else(|| {
            let name = iana_time_zone::get_timezone().ok()?;
            calendar_data::zone(&name)
        })
        .unwrap_or(Tz::UTC)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().expect("a day")
    }

    #[test]
    fn views_show_whole_weeks() {
        let days = |view: View, starts| view.days(day("2027-01-14"), starts);
        let (first, last) = days(View::Month, Weekday::Mon);
        assert_eq!((first, last), (day("2026-12-28"), day("2027-01-31")));
        let (first, last) = days(View::Month, Weekday::Sun);
        assert_eq!((first, last), (day("2026-12-27"), day("2027-02-06")));
        let (first, last) = days(View::Week, Weekday::Mon);
        assert_eq!((first, last), (day("2027-01-11"), day("2027-01-17")));
        assert_eq!(days(View::Day, Weekday::Mon).0, day("2027-01-14"));
        let three = days(View::ThreeDays, Weekday::Mon);
        assert_eq!(three, (day("2027-01-14"), day("2027-01-16")));
        let work = (day("2027-01-11"), day("2027-01-15"));
        for starts in [Weekday::Mon, Weekday::Sat, Weekday::Sun] {
            assert_eq!(days(View::WorkWeek, starts), work);
        }
        // A Sunday is in the week before or in the one after.
        let sunday = |starts| View::WorkWeek.days(day("2027-01-17"), starts).0;
        assert_eq!(sunday(Weekday::Mon), day("2027-01-11"));
        assert_eq!(sunday(Weekday::Sun), day("2027-01-18"));
    }

    #[test]
    fn turning_a_month_stays_in_the_next_one() {
        let next = View::Month.turn(day("2027-01-31"), true);
        assert_eq!(next, day("2027-02-28"));
        assert_eq!(View::Month.turn(next, false), day("2027-01-28"));
        assert_eq!(View::Week.turn(next, true), day("2027-03-07"));
        assert_eq!(View::Day.turn(next, false), day("2027-02-27"));
        assert_eq!(View::ThreeDays.turn(next, true), day("2027-03-03"));
        assert_eq!(View::WorkWeek.turn(next, false), day("2027-02-21"));
    }

    #[test]
    fn choices_are_kept_and_a_damaged_file_is_not_fatal() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(Settings::read(folder.path()), Settings::default());
        let chosen = Settings {
            opens_in: View::Week,
            week_starts: Weekday::Sun,
            week_numbers: false,
            zone: Some("Asia/Tokyo".to_owned()),
            second_zone: Some("Europe/Oslo".to_owned()),
            shortcuts: false,
            folded: vec!["one".to_owned()],
        };
        chosen.write(folder.path()).expect("writes");
        assert_eq!(Settings::read(folder.path()), chosen);
        assert_eq!(chosen.zone(), Tz::Asia__Tokyo);
        assert_eq!(chosen.second_zone(), Some(Tz::Europe__Oslo));
        std::fs::write(folder.path().join(FILE), "{").expect("writes");
        assert_eq!(Settings::read(folder.path()), Settings::default());
    }
}
