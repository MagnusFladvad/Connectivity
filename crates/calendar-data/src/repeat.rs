//! How an event repeats (RFC 5545's `RRULE`).

use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};
use chrono_tz::Tz;

use crate::text::Property;
use crate::{DataError, Moment};

/// The unit of a repeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Every {
    Day,
    Week,
    Month,
    Year,
}

impl Every {
    fn written(self) -> &'static str {
        match self {
            Self::Day => "DAILY",
            Self::Week => "WEEKLY",
            Self::Month => "MONTHLY",
            Self::Year => "YEARLY",
        }
    }
}

/// A weekday, or a certain one of the month: the second (2) or the last (-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekdayOf {
    /// Which one of the month; 0 for all.
    pub which: i8,
    /// The weekday.
    pub day: Weekday,
}

/// When a repeat ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    /// It goes on.
    Never,
    /// After so many times.
    After(u32),
    /// With the last one that starts no later than this.
    Until(Moment),
}

/// How an event repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeat {
    /// The unit.
    pub every: Every,
    /// Every how many units.
    pub interval: u16,
    /// On which weekdays. None means the start's.
    pub weekdays: Vec<WeekdayOf>,
    /// On which days of the month, -1 being the last. None means the start's.
    pub month_days: Vec<i8>,
    /// When it ends.
    pub ends: Ends,
    /// Parts of the rule that this app shows nothing about, kept as they are.
    pub other: Vec<(String, String)>,
}

impl Repeat {
    /// Once every unit, without an end.
    #[must_use]
    pub fn new(every: Every) -> Self {
        Self {
            every,
            interval: 1,
            weekdays: Vec::new(),
            month_days: Vec::new(),
            ends: Ends::Never,
            other: Vec::new(),
        }
    }

    /// Leaves out days that the start says already. Such a repeat follows the
    /// event when it is moved to another day.
    #[must_use]
    pub fn settled(mut self, start: Moment) -> Self {
        let day = start.clock().date();
        let own = WeekdayOf {
            which: 0,
            day: day.weekday(),
        };
        if self.every == Every::Week && self.weekdays == [own] {
            self.weekdays.clear();
        }
        let of_month = i8::try_from(day.day()).unwrap_or_default();
        if self.every == Every::Month && self.month_days == [of_month] {
            self.month_days.clear();
        }
        self
    }

    /// The same repeat for an event moved from one day to another. Days that
    /// the user picked beside the start's stay as they are.
    #[must_use]
    pub fn moved(mut self, from: NaiveDate, to: NaiveDate) -> Self {
        if from == to {
            return self;
        }
        if let [only] = self.weekdays.as_mut_slice()
            && only.day == from.weekday()
        {
            only.day = to.weekday();
            only.which = match only.which {
                0 => 0,
                -1 if is_last_week(to) => -1,
                _ => week_of_month(to),
            };
        }
        if let [only] = self.month_days.as_mut_slice()
            && u32::try_from(*only) == Ok(from.day())
        {
            *only = i8::try_from(to.day()).unwrap_or(1);
        }
        self
    }

    /// The property of a calendar file.
    #[must_use]
    pub fn property(&self) -> Property {
        Property::new("RRULE", self.to_string())
    }

    /// The rule with its end as a clock time in the start's zone, as if that
    /// were UTC. Repeats are counted on the clock: a daily event at 18:00 stays
    /// at 18:00 when summer time starts.
    fn on_the_clock(&self, zone: Option<Tz>) -> String {
        let mut local = self.clone();
        if let Ends::Until(until) = self.ends {
            let clock = match until {
                Moment::Day(day) => day.and_hms_opt(23, 59, 59).unwrap_or(until.clock()),
                Moment::Time(..) => until.seen_in(zone.unwrap_or(Tz::UTC)),
            };
            local.ends = Ends::Until(Moment::Time(clock, Tz::UTC));
        }
        local.to_string()
    }

    /// The clock times of the repeats of something that starts at `start`, in
    /// order, without an end if the rule has none.
    pub(crate) fn clock_times(&self, start: Moment) -> Vec<NaiveDateTime> {
        /// No service takes later dates, and none keeps longer repeats.
        const LAST_YEAR: i32 = 2100;
        const MOST: u16 = u16::MAX;
        let text = format!(
            "DTSTART:{}\nRRULE:{}",
            start.clock().format("%Y%m%dT%H%M%SZ"),
            self.on_the_clock(start.zone())
        );
        let Ok(set) = text.parse::<rrule::RRuleSet>() else {
            return vec![start.clock()];
        };
        let times = (&set).into_iter().take(usize::from(MOST));
        times
            .map(|time| time.naive_utc())
            .take_while(|time| time.year() <= LAST_YEAR)
            .collect()
    }
}

/// Which one of its weekday in the month a day is.
#[must_use]
fn week_of_month(day: NaiveDate) -> i8 {
    i8::try_from((day.day() - 1) / 7 + 1).unwrap_or(1)
}

fn is_last_week(day: NaiveDate) -> bool {
    (day + Duration::days(7)).month() != day.month()
}

const WEEKDAYS: [(&str, Weekday); 7] = [
    ("MO", Weekday::Mon),
    ("TU", Weekday::Tue),
    ("WE", Weekday::Wed),
    ("TH", Weekday::Thu),
    ("FR", Weekday::Fri),
    ("SA", Weekday::Sat),
    ("SU", Weekday::Sun),
];

impl fmt::Display for WeekdayOf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.which != 0 {
            write!(f, "{}", self.which)?;
        }
        let known = WEEKDAYS.iter().find(|(_, day)| *day == self.day);
        f.write_str(known.map_or("MO", |(name, _)| name))
    }
}

impl FromStr for WeekdayOf {
    type Err = DataError;

    fn from_str(text: &str) -> Result<Self, DataError> {
        let bad = || DataError::bad("repeat", text);
        let cut = text.len().checked_sub(2).ok_or_else(bad)?;
        let (which, name) = text.split_at_checked(cut).ok_or_else(bad)?;
        let known = WEEKDAYS.iter().find(|(known, _)| *known == name);
        Ok(Self {
            which: match which {
                "" => 0,
                which => which.parse().map_err(|_| bad())?,
            },
            day: known.ok_or_else(bad)?.1,
        })
    }
}

fn list<T: fmt::Display>(items: &[T]) -> String {
    let items: Vec<String> = items.iter().map(ToString::to_string).collect();
    items.join(",")
}

impl fmt::Display for Repeat {
    /// The rule, as calendar files write it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FREQ={}", self.every.written())?;
        match self.ends {
            Ends::Never => {}
            Ends::After(times) => write!(f, ";COUNT={times}")?,
            Ends::Until(until) => write!(f, ";UNTIL={}", until_utc(until).property("").value)?,
        }
        if self.interval > 1 {
            write!(f, ";INTERVAL={}", self.interval)?;
        }
        if !self.weekdays.is_empty() {
            write!(f, ";BYDAY={}", list(&self.weekdays))?;
        }
        if !self.month_days.is_empty() {
            write!(f, ";BYMONTHDAY={}", list(&self.month_days))?;
        }
        for (name, value) in &self.other {
            write!(f, ";{name}={value}")?;
        }
        Ok(())
    }
}

/// An end is a day or a time in UTC, never a time in another zone.
fn until_utc(until: Moment) -> Moment {
    match until {
        Moment::Day(_) => until,
        Moment::Time(..) => Moment::Time(until.instant(Tz::UTC).naive_utc(), Tz::UTC),
    }
}

impl FromStr for Repeat {
    type Err = DataError;

    fn from_str(rule: &str) -> Result<Self, DataError> {
        let bad = || DataError::bad("repeat", rule);
        let mut every = None;
        let mut repeat = Self::new(Every::Day);
        for part in rule.trim().split(';').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').ok_or_else(bad)?;
            match name {
                "FREQ" => {
                    every = Some(match value {
                        "DAILY" => Every::Day,
                        "WEEKLY" => Every::Week,
                        "MONTHLY" => Every::Month,
                        "YEARLY" => Every::Year,
                        _ => return Err(bad()),
                    });
                }
                "INTERVAL" => repeat.interval = value.parse().map_err(|_| bad())?,
                "COUNT" => repeat.ends = Ends::After(value.parse().map_err(|_| bad())?),
                "UNTIL" => {
                    let until = Moment::read(&Property::new("UNTIL", ""), value, Tz::UTC)?;
                    repeat.ends = Ends::Until(until);
                }
                "BYDAY" => {
                    let days = value.split(',').map(str::parse);
                    repeat.weekdays = days.collect::<Result<_, _>>()?;
                }
                "BYMONTHDAY" => {
                    let days = value.split(',').map(str::parse);
                    repeat.month_days = days.collect::<Result<_, _>>().map_err(|_| bad())?;
                }
                _ => repeat.other.push((name.to_owned(), value.to_owned())),
            }
        }
        repeat.every = every.ok_or_else(bad)?;
        repeat.interval = repeat.interval.max(1);
        Ok(repeat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(text: &str) -> Moment {
        let clock = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("works");
        Moment::Time(clock, Tz::Europe__Oslo)
    }

    fn days(rule: &str, start: &str) -> Vec<String> {
        let times = rule
            .parse::<Repeat>()
            .expect("works")
            .clock_times(time(start));
        let days = times.iter().take(4).map(|time| time.format("%m-%d %H:%M"));
        days.map(|day| day.to_string()).collect()
    }

    #[test]
    fn rules_are_written_as_they_are_read() {
        for rule in [
            "FREQ=DAILY",
            "FREQ=WEEKLY;COUNT=10;INTERVAL=2;BYDAY=TU,TH;WKST=SU",
            "FREQ=MONTHLY;UNTIL=20271231T225959Z;BYDAY=-1FR",
            "FREQ=YEARLY;UNTIL=20301231;BYMONTHDAY=14;BYMONTH=1",
        ] {
            assert_eq!(rule.parse::<Repeat>().expect("works").to_string(), rule);
        }
        for bad in [
            "",
            "FREQ=HOURLY",
            "INTERVAL=2",
            "FREQ=DAILY;COUNT=x",
            "FREQ=WEEKLY;BYDAY=é",
        ] {
            assert!(bad.parse::<Repeat>().is_err(), "{bad}");
        }
    }

    #[test]
    fn repeats_keep_their_clock_time() {
        // Summer time starts on 28 March 2027.
        assert_eq!(
            days("FREQ=DAILY", "2027-03-27 18:00"),
            ["03-27 18:00", "03-28 18:00", "03-29 18:00", "03-30 18:00"]
        );
        // 23:59:59 on the 29th in Oslo.
        assert_eq!(
            days("FREQ=DAILY;UNTIL=20270329T215959Z", "2027-03-28 23:30"),
            ["03-28 23:30", "03-29 23:30"]
        );
        assert_eq!(
            days("FREQ=MONTHLY;BYDAY=-1FR;COUNT=2", "2027-01-29 08:00"),
            ["01-29 08:00", "02-26 08:00"]
        );
        // Months without a 31st are passed over.
        assert_eq!(
            days("FREQ=MONTHLY;COUNT=2", "2027-01-31 08:00"),
            ["01-31 08:00", "03-31 08:00"]
        );
    }

    #[test]
    fn a_repeat_follows_its_event() {
        let start = time("2027-01-14 18:00");
        let weekly: Repeat = "FREQ=WEEKLY;BYDAY=TH".parse().expect("works");
        assert_eq!(weekly.settled(start).to_string(), "FREQ=WEEKLY");
        let (from, to) = (
            start.clock().date(),
            time("2027-01-19 18:00").clock().date(),
        );
        let second: Repeat = "FREQ=MONTHLY;BYDAY=2TH".parse().expect("works");
        assert_eq!(second.moved(from, to).to_string(), "FREQ=MONTHLY;BYDAY=3TU");
        let both: Repeat = "FREQ=WEEKLY;BYDAY=TU,TH".parse().expect("works");
        assert_eq!(both.clone().moved(from, to), both);
    }
}
