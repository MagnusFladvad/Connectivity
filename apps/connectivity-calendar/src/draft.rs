//! An event as it is written in a form, before it is one. The window, the
//! command line and assistants all make and change events with it.

use calendar_data::{Alert, Ends, Event, Every, Moment, Person, Repeat, Tz, WeekdayOf};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

use crate::Problem;

const DAY: &str = "%Y-%m-%d";
const CLOCK: &str = "%H:%M";
/// The most for "every … days" and for "… times". Some services take no more.
const MOST: u32 = 999;

/// How often an event takes place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Rhythm {
    #[default]
    Never,
    Day,
    Week,
    Month,
    Year,
    /// By a rule that the form can't show. It stays as it is.
    Kept,
}

/// Which day of the month an event repeats on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Monthly {
    /// The same date.
    #[default]
    Date,
    /// The same weekday, such as the second Thursday.
    Weekday,
    /// The last such weekday.
    LastWeekday,
}

/// When repeats end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Ending {
    #[default]
    Never,
    On,
    After,
}

/// How an event repeats, as in a form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeats {
    /// The unit.
    pub every: Rhythm,
    /// Every how many units.
    pub interval: String,
    /// The weekdays of a weekly event, Monday first.
    pub weekdays: [bool; 7],
    /// The day of a monthly event.
    pub monthly: Monthly,
    /// How it ends.
    pub ends: Ending,
    /// The last day.
    pub until: String,
    /// How many times.
    pub times: String,
}

impl Default for Repeats {
    fn default() -> Self {
        Self {
            every: Rhythm::Never,
            interval: "1".to_owned(),
            weekdays: [false; 7],
            monthly: Monthly::Date,
            ends: Ending::Never,
            until: String::new(),
            times: "10".to_owned(),
        }
    }
}

/// An event in a form.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Draft {
    pub title: String,
    pub place: String,
    pub note: String,
    pub all_day: bool,
    /// Such as 2027-01-14.
    pub start_day: String,
    /// Such as 18:00.
    pub start_time: String,
    /// The last day, also of whole days.
    pub end_day: String,
    pub end_time: String,
    /// The time zone of both times.
    pub zone: String,
    pub repeats: Repeats,
    /// Its own color.
    pub color: Option<String>,
    /// Who is invited.
    pub people: Vec<Person>,
    /// `None` for what is usual in the calendar.
    pub alerts: Option<Vec<Alert>>,
    /// The start as it was last whole, while the user types another.
    was: NaiveDateTime,
    /// The event it was made from. What the form doesn't show stays.
    base: Option<Box<Event>>,
}

/// Reads a day such as 2027-01-14.
pub(crate) fn read_day(what: &str, text: &str) -> Result<NaiveDate, Problem> {
    let day = NaiveDate::parse_from_str(text.trim(), DAY);
    let day = day.ok().filter(|day| (1970..=2037).contains(&day.year()));
    day.ok_or_else(|| Problem::input(what, text, "2027-01-14"))
}

fn read_clock(what: &str, text: &str) -> Result<NaiveTime, Problem> {
    // Browsers add seconds when they aren't zero.
    let clock = NaiveTime::parse_from_str(text.trim(), CLOCK)
        .or_else(|_| NaiveTime::parse_from_str(text.trim(), "%H:%M:%S"));
    clock.map_err(|_| Problem::input(what, text, "18:00"))
}

fn read_number(what: &str, text: &str) -> Result<u32, Problem> {
    let number = text.trim().parse().ok();
    let number = number.filter(|number| (1..=MOST).contains(number));
    number.ok_or_else(|| Problem::Other(format!("{what}: must be a number from 1 to {MOST}.")))
}

/// Which such weekday of its month a day is, from 1.
fn week_of_month(day: NaiveDate) -> i8 {
    i8::try_from(day.day0() / 7 + 1).unwrap_or(1)
}

impl Draft {
    /// A new event that starts then and lasts so many minutes.
    #[must_use]
    pub fn new(start: NaiveDateTime, minutes: u32, zone: Tz) -> Self {
        let end = start + Duration::minutes(i64::from(minutes));
        Self {
            title: String::new(),
            place: String::new(),
            note: String::new(),
            all_day: false,
            start_day: start.format(DAY).to_string(),
            start_time: start.format(CLOCK).to_string(),
            end_day: end.format(DAY).to_string(),
            end_time: end.format(CLOCK).to_string(),
            zone: zone.name().to_owned(),
            repeats: Repeats::default(),
            color: None,
            people: Vec::new(),
            alerts: None,
            was: start,
            base: None,
        }
    }

    /// An event to change. `zone` is for an event of whole days that gets
    /// times.
    #[must_use]
    pub fn of(event: &Event, zone: Tz) -> Self {
        let own = event.start.zone().unwrap_or(zone);
        let start = event.start.clock();
        let mut end = event.end.seen_in(own);
        let mut draft = Self::new(start, 0, own);
        if event.all_day() {
            end -= Duration::days(1);
            draft.all_day = true;
            // Offered when the user wants times after all.
            "09:00".clone_into(&mut draft.start_time);
            draft.was = start + Duration::hours(9);
            "10:00".clone_into(&mut draft.end_time);
        } else {
            draft.end_time = end.format(CLOCK).to_string();
        }
        draft.end_day = end.format(DAY).to_string();
        draft.title.clone_from(&event.title);
        draft.place.clone_from(&event.place);
        draft.note.clone_from(&event.note);
        draft.color.clone_from(&event.color);
        draft.alerts.clone_from(&event.alerts);
        draft.people.clone_from(&event.people);
        draft.repeats = Repeats::of(event);
        draft.base = Some(Box::new(event.clone()));
        draft
    }

    /// The same event once more, as a new one without its people.
    #[must_use]
    pub fn duplicate(event: &Event, zone: Tz) -> Self {
        let mut draft = Self::of(event, zone);
        draft.people.clear();
        if let Some(base) = &mut draft.base {
            base.organizer = None;
            base.replaces = None;
            base.except.clear();
        }
        draft
    }

    /// Moves the start. The end keeps its distance, and a weekly event the
    /// other days it is on.
    pub fn set_start(&mut self, day: &str, time: &str) {
        day.clone_into(&mut self.start_day);
        time.clone_into(&mut self.start_time);
        let Ok(now) = self.start() else {
            return;
        };
        let before = if self.all_day {
            self.was.date().and_time(NaiveTime::MIN)
        } else {
            self.was
        };
        self.was = if self.all_day {
            now.date().and_time(self.was.time())
        } else {
            now
        };
        if let Ok(end) = self.end() {
            let end = end + (now - before);
            self.end_day = end.format(DAY).to_string();
            if !self.all_day {
                self.end_time = end.format(CLOCK).to_string();
            }
        }
        let of = |time: NaiveDateTime| time.weekday().num_days_from_monday() as usize;
        if of(before) != of(now) {
            self.repeats.weekdays[of(before)] = false;
            self.repeats.weekdays[of(now)] = true;
        }
    }

    /// Adds someone to invite. Whoever is there already stays as they are.
    pub fn invite(&mut self, email: &str) -> Result<(), Problem> {
        let email = email.trim();
        let parts = email.split_once('@');
        let is_address = parts.is_some_and(|(name, place)| {
            !name.is_empty() && place.contains('.') && !place.contains('@')
        });
        if !is_address || email.contains(|c: char| c.is_whitespace() || "<>,;\"".contains(c)) {
            return Err(Problem::input(
                "Email address",
                email,
                "someone@example.org",
            ));
        }
        if !self.people.iter().any(|person| person.is(email)) {
            self.people.push(Person::new(email));
        }
        Ok(())
    }

    /// Takes someone out who was invited.
    pub fn uninvite(&mut self, email: &str) -> Result<(), Problem> {
        let before = self.people.len();
        self.people.retain(|person| !person.is(email.trim()));
        if self.people.len() == before {
            return Err(Problem::Other(format!("{email} is not invited.")));
        }
        Ok(())
    }

    /// The start on the clock; midnight for whole days.
    fn start(&self) -> Result<NaiveDateTime, Problem> {
        let day = read_day("Starts", &self.start_day)?;
        Ok(day.and_time(self.clock_of("Starts", &self.start_time)?))
    }

    fn end(&self) -> Result<NaiveDateTime, Problem> {
        let day = read_day("Ends", &self.end_day)?;
        Ok(day.and_time(self.clock_of("Ends", &self.end_time)?))
    }

    fn clock_of(&self, what: &str, text: &str) -> Result<NaiveTime, Problem> {
        if self.all_day {
            Ok(NaiveTime::MIN)
        } else {
            read_clock(what, text)
        }
    }

    /// The first day, if it is one.
    #[must_use]
    pub fn first_day(&self) -> Option<NaiveDate> {
        read_day("", &self.start_day).ok()
    }

    /// The event, or what is wrong with the form.
    pub fn event(&self) -> Result<Event, Problem> {
        let zone = calendar_data::zone(&self.zone)
            .ok_or_else(|| Problem::input("Time zone", &self.zone, "Europe/Oslo"))?;
        let (start, end) = (self.start()?, self.end()?);
        let (start, end) = if self.all_day {
            let after = end.date() + Duration::days(1);
            (Moment::Day(start.date()), Moment::Day(after))
        } else {
            (Moment::Time(start, zone), Moment::Time(end, zone))
        };
        let base = self.base.as_deref();
        let mut event = base.map_or_else(|| Event::new(String::new(), start, end), Event::clone);
        // An end in a zone of its own, as of a flight, stays there if it is
        // the same time.
        let same_end = base.is_some_and(|base| {
            base.end.is_day() == end.is_day() && base.end.instant(zone) == end.instant(zone)
        });
        event.start = start;
        if !same_end {
            event.end = end;
        }
        self.title.trim().clone_into(&mut event.title);
        self.place.trim().clone_into(&mut event.place);
        event.note.clone_from(&self.note);
        event.color.clone_from(&self.color);
        event.alerts.clone_from(&self.alerts);
        event.people.clone_from(&self.people);
        let untouched = base.is_some_and(|base| {
            self.repeats == Repeats::of(base) && base.start.clock().date() == start.clock().date()
        });
        if !untouched {
            event.repeat = self.repeats.rule(start, event.repeat.take())?;
        }
        event.check()?;
        if let Some(repeat) = &event.repeat
            && let Ends::Until(until) = repeat.ends
            && until.instant(zone) < start.instant(zone)
        {
            return Err(Problem::Other(
                "The last day of the repeats is before the event.".to_owned(),
            ));
        }
        Ok(event)
    }
}

impl Repeats {
    /// How an event repeats. The weekday it starts on is always ticked.
    #[must_use]
    pub fn of(event: &Event) -> Self {
        let start = event.start;
        let mut shown = Self::default();
        let first = start.clock().weekday().num_days_from_monday() as usize;
        shown.weekdays[first] = true;
        let Some(repeat) = &event.repeat else {
            return shown;
        };
        let settled = repeat.clone().settled(start);
        shown.every = match settled.every {
            Every::Day => Rhythm::Day,
            Every::Week => Rhythm::Week,
            Every::Month => Rhythm::Month,
            Every::Year => Rhythm::Year,
        };
        shown.interval = settled.interval.to_string();
        if settled.every == Every::Week {
            for one in &settled.weekdays {
                shown.weekdays[one.day.num_days_from_monday() as usize] = true;
            }
        }
        if settled.every == Every::Month
            && let [one] = settled.weekdays.as_slice()
        {
            shown.monthly = match nth(&settled, *one) {
                Some(-1) => Monthly::LastWeekday,
                _ => Monthly::Weekday,
            };
        }
        match settled.ends {
            Ends::Never => {}
            Ends::After(times) => {
                shown.ends = Ending::After;
                shown.times = times.to_string();
            }
            Ends::Until(until) => {
                shown.ends = Ending::On;
                let day = until.seen_in(start.zone().unwrap_or(Tz::UTC)).date();
                shown.until = day.format(DAY).to_string();
            }
        }
        // Whatever the form can't say is left alone.
        let said = shown.rule(start, None).ok().flatten();
        let fits = said.is_some_and(|said| {
            let same_days = said.weekdays_as_one() == settled.weekdays_as_one();
            said.interval == settled.interval && same_days && said.month_days == settled.month_days
        });
        if !fits {
            shown.every = Rhythm::Kept;
        }
        shown
    }

    /// The rule for an event that starts then. `kept` is the rule it had.
    fn rule(&self, start: Moment, kept: Option<Repeat>) -> Result<Option<Repeat>, Problem> {
        let every = match self.every {
            Rhythm::Never => return Ok(None),
            Rhythm::Kept => return Ok(kept),
            Rhythm::Day => Every::Day,
            Rhythm::Week => Every::Week,
            Rhythm::Month => Every::Month,
            Rhythm::Year => Every::Year,
        };
        let day = start.clock().date();
        let mut repeat = Repeat::new(every);
        let interval = read_number("Repeats every", &self.interval)?;
        repeat.interval = u16::try_from(interval).unwrap_or(1);
        if every == Every::Week {
            let first = day.weekday();
            let days = WEEK.into_iter().zip(self.weekdays);
            let days = days.filter(|(day, ticked)| *ticked || *day == first);
            repeat.weekdays = days.map(|(day, _)| WeekdayOf { which: 0, day }).collect();
        }
        if every == Every::Month && self.monthly != Monthly::Date {
            repeat.weekdays = vec![WeekdayOf {
                which: 0,
                day: day.weekday(),
            }];
            let nth = match (self.monthly, week_of_month(day)) {
                // Few months have a fifth one.
                (Monthly::LastWeekday, _) | (_, 5) => -1,
                (_, nth) => nth,
            };
            // The way Proton's web app shows it; others read both.
            repeat.other.push(("BYSETPOS".to_owned(), nth.to_string()));
        }
        repeat.ends = match self.ends {
            Ending::Never => Ends::Never,
            Ending::After => Ends::After(read_number("Times", &self.times)?),
            Ending::On => Ends::on(read_day("Last day", &self.until)?, start),
        };
        Ok(Some(repeat.settled(start)))
    }
}

/// The days of the week, Monday first.
pub(crate) const WEEK: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];

/// Which one of the month a rule's only weekday is, in either way to write it.
fn nth(repeat: &Repeat, one: WeekdayOf) -> Option<i64> {
    if one.which != 0 {
        return Some(i64::from(one.which));
    }
    let position = repeat.other.iter().find(|(name, _)| name == "BYSETPOS");
    position.and_then(|(_, value)| value.parse().ok())
}

/// The days of a rule, in an order of their own.
type Days = (Vec<(u32, i64)>, Vec<(String, String)>);

trait AsOne {
    fn weekdays_as_one(&self) -> Days;
}

impl AsOne for Repeat {
    /// The weekdays and all else, the same for both ways to write them.
    fn weekdays_as_one(&self) -> Days {
        let position = if self.weekdays.len() == 1 {
            nth(self, self.weekdays[0])
        } else {
            None
        };
        let mut days: Vec<(u32, i64)> = self
            .weekdays
            .iter()
            .map(|one| {
                let which = position.unwrap_or_else(|| i64::from(one.which));
                (one.day.num_days_from_monday(), which)
            })
            .collect();
        days.sort_unstable();
        // The day a week starts on matters only for every other week.
        let ignored = |name: &str| {
            (name == "BYSETPOS" && position.is_some()) || (name == "WKST" && self.interval == 1)
        };
        let other = self.other.iter().filter(|(name, _)| !ignored(name));
        (days, other.cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{day, shown, time};

    fn dinner() -> Event {
        let (start, end) = (time("2027-01-14 18:00"), time("2027-01-14 20:00"));
        shown("Dinner", start, end).entry.event
    }

    #[test]
    fn a_form_that_nobody_touched_changes_nothing() {
        let mut event = dinner();
        event.note = "Bring the tickets\n".to_owned();
        for rule in [
            "FREQ=DAILY;INTERVAL=3",
            "FREQ=WEEKLY;BYDAY=TU,TH;COUNT=10",
            "FREQ=WEEKLY;BYDAY=TH",
            "FREQ=MONTHLY;BYDAY=2TH",
            "FREQ=MONTHLY;BYDAY=TH;BYSETPOS=2",
            "FREQ=MONTHLY;BYMONTHDAY=1,15",
            "FREQ=YEARLY;UNTIL=20301231T225959Z",
            "FREQ=YEARLY;BYWEEKNO=2",
        ] {
            event.repeat = Some(rule.parse().expect("a rule"));
            let same = Draft::of(&event, Tz::UTC).event().expect("is fine");
            assert_eq!(same, event, "{rule}");
        }
    }

    #[test]
    fn the_form_says_what_it_cannot_show() {
        let mut event = dinner();
        let mut every = |rule: &str| {
            event.repeat = Some(rule.parse().expect("a rule"));
            Repeats::of(&event).every
        };
        assert_eq!(every("FREQ=WEEKLY;INTERVAL=2;BYDAY=TH"), Rhythm::Week);
        assert_eq!(every("FREQ=MONTHLY;BYDAY=2TH"), Rhythm::Month);
        for rule in [
            "FREQ=MONTHLY;BYDAY=3FR",
            "FREQ=MONTHLY;BYMONTHDAY=1,15",
            "FREQ=YEARLY;BYWEEKNO=2",
            "FREQ=WEEKLY;BYDAY=TU",
        ] {
            assert_eq!(every(rule), Rhythm::Kept, "{rule}");
        }
    }

    #[test]
    fn the_end_and_the_weekday_follow_the_start() {
        let mut event = dinner();
        event.repeat = Some("FREQ=WEEKLY;BYDAY=TU,TH".parse().expect("a rule"));
        let mut draft = Draft::of(&event, Tz::UTC);
        draft.set_start("2027-01-15", "23:00");
        assert_eq!((&*draft.end_day, &*draft.end_time), ("2027-01-16", "01:00"));
        let moved = draft.event().expect("is fine");
        let rule = moved.repeat.expect("repeats").to_string();
        assert_eq!(rule, "FREQ=WEEKLY;BYDAY=TU,FR");
        // A day that is typed only in part moves nothing.
        draft.set_start("2027-01-", "23:00");
        assert_eq!(draft.end_day, "2027-01-16");
        assert!(draft.event().is_err());
        // The end follows once the day is whole again.
        draft.set_start("2027-01-20", "23:00");
        assert_eq!(draft.end_day, "2027-01-21");
    }

    #[test]
    fn whole_days_are_written_with_their_last_day() {
        let (start, end) = (day("2027-01-15"), day("2027-01-17"));
        let trip = shown("Trip", Moment::Day(start), Moment::Day(end));
        let mut draft = Draft::of(&trip.entry.event, Tz::Europe__Oslo);
        assert_eq!(draft.end_day, "2027-01-16");
        assert_eq!(draft.event().expect("is fine"), trip.entry.event);
        draft.all_day = false;
        let timed = draft.event().expect("is fine");
        assert_eq!(timed.start, time("2027-01-15 09:00"));
        assert_eq!(timed.end, time("2027-01-16 10:00"));
    }

    #[test]
    fn a_monthly_event_can_follow_the_weekday() {
        let mut draft = Draft::of(&dinner(), Tz::UTC);
        draft.repeats.every = Rhythm::Month;
        let rule = |draft: &Draft| {
            let event = draft.event().expect("is fine");
            event.repeat.expect("repeats").to_string()
        };
        assert_eq!(rule(&draft), "FREQ=MONTHLY");
        draft.repeats.monthly = Monthly::Weekday;
        assert_eq!(rule(&draft), "FREQ=MONTHLY;BYDAY=TH;BYSETPOS=2");
        draft.repeats.monthly = Monthly::LastWeekday;
        assert_eq!(rule(&draft), "FREQ=MONTHLY;BYDAY=TH;BYSETPOS=-1");
        draft.repeats.monthly = Monthly::Weekday;
        draft.set_start("2027-01-29", "18:00");
        assert_eq!(rule(&draft), "FREQ=MONTHLY;BYDAY=FR;BYSETPOS=-1");
    }

    #[test]
    fn an_end_in_another_zone_stays_there() {
        let mut flight = dinner();
        let landing = NaiveDate::from_ymd_opt(2027, 1, 15).and_then(|day| day.and_hms_opt(9, 0, 0));
        flight.end = Moment::Time(landing.expect("a time"), Tz::Asia__Tokyo);
        let mut draft = Draft::of(&flight, Tz::UTC);
        assert_eq!((&*draft.end_day, &*draft.end_time), ("2027-01-15", "01:00"));
        assert_eq!(draft.event().expect("is fine").end, flight.end);
        draft.end_time = "02:00".to_owned();
        assert_eq!(
            draft.event().expect("is fine").end,
            time("2027-01-15 02:00")
        );
    }

    #[test]
    fn people_are_added_once_and_need_an_address() {
        let mut draft = Draft::of(&dinner(), Tz::UTC);
        draft.invite(" a@example.org ").expect("an address");
        draft.people[0].answer = calendar_data::Answer::Yes;
        draft.invite("A@example.org").expect("an address");
        assert_eq!(draft.people.len(), 1);
        for wrong in [
            "",
            "a",
            "@example.org",
            "a@b",
            "a@b@c.org",
            "A <a@example.org>",
        ] {
            assert!(draft.invite(wrong).is_err(), "{wrong}");
        }
        assert_eq!(draft.event().expect("is fine").people, draft.people);
        assert!(draft.uninvite("b@example.org").is_err());
        draft.uninvite("A@EXAMPLE.org").expect("is there");
        assert!(draft.people.is_empty());
    }

    #[test]
    fn what_makes_no_sense_is_said() {
        let good = Draft::of(&dinner(), Tz::UTC);
        let says = |change: fn(&mut Draft)| {
            let mut draft = good.clone();
            change(&mut draft);
            draft.event().expect_err("is wrong").to_string()
        };
        assert_eq!(
            says(|draft| draft.end_time = "17:00".to_owned()),
            "The event ends before it starts."
        );
        assert_eq!(
            says(|draft| draft.start_day = "14.1.2027".to_owned()),
            "Starts: \"14.1.2027\" is not like 2027-01-14."
        );
        assert_eq!(
            says(|draft| draft.zone = "Mars".to_owned()),
            "Time zone: \"Mars\" is not like Europe/Oslo."
        );
        assert_eq!(
            says(|draft| {
                draft.repeats.every = Rhythm::Day;
                draft.repeats.interval = "0".to_owned();
            }),
            "Repeats every: must be a number from 1 to 999."
        );
        assert_eq!(
            says(|draft| {
                draft.repeats.every = Rhythm::Day;
                draft.repeats.ends = Ending::On;
                draft.repeats.until = "2027-01-13".to_owned();
            }),
            "The last day of the repeats is before the event."
        );
    }
}
