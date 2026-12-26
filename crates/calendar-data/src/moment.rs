//! When something starts or ends.

use chrono::{DateTime, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use crate::text::Property;
use crate::{DataError, zones};

const DAY: &str = "%Y%m%d";
const TIME: &str = "%Y%m%dT%H%M%S";

/// A whole day, or a time in a zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A whole day, the same everywhere.
    Day(NaiveDate),
    /// What the clock shows in a zone.
    Time(NaiveDateTime, Tz),
}

impl Moment {
    /// What the clock shows there; midnight for a whole day.
    #[must_use]
    pub fn clock(self) -> NaiveDateTime {
        match self {
            Self::Day(day) => day.and_time(NaiveTime::MIN),
            Self::Time(time, _) => time,
        }
    }

    /// Whether it is a whole day.
    #[must_use]
    pub fn is_day(self) -> bool {
        matches!(self, Self::Day(_))
    }

    /// The zone, unless it is a whole day.
    #[must_use]
    pub fn zone(self) -> Option<Tz> {
        match self {
            Self::Day(_) => None,
            Self::Time(_, zone) => Some(zone),
        }
    }

    /// The point in time. A whole day starts at midnight in `zone`.
    #[must_use]
    pub fn instant(self, zone: Tz) -> DateTime<Utc> {
        let zone = self.zone().unwrap_or(zone);
        instant(self.clock(), zone)
    }

    /// What the clock shows in `zone` then. A whole day stays that day.
    #[must_use]
    pub fn seen_in(self, zone: Tz) -> NaiveDateTime {
        match self {
            Self::Day(_) => self.clock(),
            Self::Time(..) => self.instant(zone).with_timezone(&zone).naive_local(),
        }
    }

    /// The same kind of moment with another clock time.
    #[must_use]
    pub fn at(self, clock: NaiveDateTime) -> Self {
        match self {
            Self::Day(_) => Self::Day(clock.date()),
            Self::Time(_, zone) => Self::Time(clock, zone),
        }
    }

    /// As a property of a calendar file.
    #[must_use]
    pub fn property(self, name: &str) -> Property {
        match self {
            Self::Day(day) => {
                Property::new(name, day.format(DAY).to_string()).with("VALUE", "DATE")
            }
            Self::Time(time, Tz::UTC) => Property::new(name, format!("{}Z", time.format(TIME))),
            Self::Time(time, zone) => {
                Property::new(name, time.format(TIME).to_string()).with("TZID", zone.name())
            }
        }
    }

    /// Reads a value of a property. A time without a zone is in `zone`.
    pub(crate) fn read(property: &Property, value: &str, zone: Tz) -> Result<Self, DataError> {
        let value = value.trim();
        let bad = || DataError::bad("time", value);
        if value.len() == 8 {
            let day = NaiveDate::parse_from_str(value, DAY).map_err(|_| bad())?;
            return Ok(Self::Day(day));
        }
        if let Some(value) = value.strip_suffix('Z') {
            let time = NaiveDateTime::parse_from_str(value, TIME).map_err(|_| bad())?;
            return Ok(Self::Time(time, Tz::UTC));
        }
        let time = NaiveDateTime::parse_from_str(value, TIME).map_err(|_| bad())?;
        let zone = match property.parameter("TZID") {
            Some(name) => zones::zone(name).ok_or_else(|| DataError::bad("time zone", name))?,
            None => zone,
        };
        Ok(Self::Time(time, zone))
    }
}

/// The point in time when a zone's clock shows this. A time that is skipped
/// when summer time starts is as much later as the clock is moved, and of a
/// time that comes twice the first is meant.
pub(crate) fn instant(clock: NaiveDateTime, zone: Tz) -> DateTime<Utc> {
    match zone.from_local_datetime(&clock) {
        LocalResult::Single(time) | LocalResult::Ambiguous(time, _) => time.with_timezone(&Utc),
        LocalResult::None => {
            let before = clock - Duration::days(1);
            match zone.from_local_datetime(&before) {
                LocalResult::Single(time) | LocalResult::Ambiguous(time, _) => {
                    time.with_timezone(&Utc) + Duration::days(1)
                }
                LocalResult::None => clock.and_utc(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("works")
    }

    #[test]
    fn a_time_is_the_same_moment_in_every_zone() {
        let time = Moment::Time(clock("2027-01-14 18:00"), Tz::Europe__Oslo);
        assert_eq!(
            time.seen_in(Tz::America__New_York),
            clock("2027-01-14 12:00")
        );
        let day = Moment::Day(clock("2027-01-14 00:00").date());
        assert_eq!(day.seen_in(Tz::America__New_York), day.clock());
    }

    #[test]
    fn a_skipped_time_is_moved_as_the_clock_is() {
        let skipped = Moment::Time(clock("2027-03-28 02:30"), Tz::Europe__Oslo);
        assert_eq!(skipped.seen_in(Tz::Europe__Oslo), clock("2027-03-28 03:30"));
    }

    #[test]
    fn moments_are_written_as_they_are_read() {
        let day = NaiveDate::from_ymd_opt(2027, 1, 14).expect("works");
        for moment in [
            Moment::Day(day),
            Moment::Time(clock("2027-01-14 18:00"), Tz::Europe__Oslo),
            Moment::Time(clock("2027-01-14 18:00"), Tz::UTC),
        ] {
            let property = moment.property("DTSTART");
            assert_eq!(
                Moment::read(&property, &property.value, Tz::Asia__Tokyo),
                Ok(moment)
            );
        }
    }
}
