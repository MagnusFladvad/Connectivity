//! What commands and assistants say about an event, in the same words.

use calendar_data::{Alert, By, Tz};
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use serde::Deserialize;

use crate::draft::read_day;
use crate::{Draft, Ending, Monthly, Problem, Rhythm};

/// What to change about an event, or what a new one is like.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, clap::Args)]
#[serde(default)]
pub struct Fields {
    /// Its title
    #[arg(long)]
    pub title: Option<String>,
    /// When it starts, as "2027-01-14 18:00", or 2027-01-14 for whole days
    #[arg(long)]
    pub start: Option<String>,
    /// When it ends, or only the time on the same day; for whole days, the last
    /// day
    #[arg(long)]
    pub end: Option<String>,
    /// The time zone of its times, as Europe/Oslo
    #[arg(long)]
    pub zone: Option<String>,
    /// Where it is
    #[arg(long = "where")]
    #[serde(rename = "where")]
    pub place: Option<String>,
    /// A note
    #[arg(long)]
    pub note: Option<String>,
    /// How often: never, day, week, month or year
    #[arg(long)]
    pub repeat: Option<String>,
    /// Every how many of those
    #[arg(long)]
    pub interval: Option<u32>,
    /// On which days: for weeks as mon,thu; for months date, weekday (such as
    /// the second Thursday) or last-weekday
    #[arg(long)]
    pub on: Option<String>,
    /// The last day it can repeat, as 2027-12-31
    #[arg(long, conflicts_with = "times")]
    pub until: Option<String>,
    /// How many times it takes place
    #[arg(long)]
    pub times: Option<u32>,
    /// An alert, as 15m, 2h, 1d or 1w before; for whole days 1d@09:00 or
    /// 0d@09:00. With email: in front, by email. Or usual, or none. Several are
    /// allowed
    #[arg(long = "alert")]
    pub alerts: Option<Vec<String>>,
    /// Someone to invite, by their email address. Several are allowed. They get
    /// an email
    #[arg(long)]
    pub invite: Option<Vec<String>>,
    /// Someone who needn't come any more, by their email address. They get an
    /// email
    #[arg(long)]
    pub uninvite: Option<Vec<String>>,
    /// A color of its own, as Fern, or none. Some services need a paid plan for it
    #[arg(long)]
    pub color: Option<String>,
}

/// Reads "2027-01-14 18:00", or a day alone.
fn read_moment(what: &str, text: &str) -> Result<(NaiveDate, Option<String>), Problem> {
    let text = text.trim();
    let (day, time) = match text.split_once([' ', 'T']) {
        Some((day, time)) => (day, Some(time.trim().to_owned())),
        None => (text, None),
    };
    Ok((read_day(what, day)?, time))
}

/// Reads an alert such as `15m`, `email:1d` or `1d@09:00`.
pub fn read_alert(text: &str) -> Result<Alert, Problem> {
    let wrong = || Problem::input("Alert", text, "15m, 2h, 1d@09:00 or email:1d");
    let (by, rest) = match text.trim().strip_prefix("email:") {
        Some(rest) => (By::Email, rest),
        None => (By::Notification, text.trim()),
    };
    let (rest, clock) = match rest.split_once('@') {
        Some((rest, clock)) => {
            let clock = NaiveTime::parse_from_str(clock, "%H:%M").map_err(|_| wrong())?;
            (rest, clock - NaiveTime::MIN)
        }
        None => (rest, Duration::zero()),
    };
    let unit = rest.chars().last().ok_or_else(wrong)?;
    let minutes = match unit {
        'm' => 1,
        'h' => 60,
        'd' => 24 * 60,
        'w' => 7 * 24 * 60,
        _ => return Err(wrong()),
    };
    if !clock.is_zero() && minutes < 24 * 60 {
        return Err(wrong());
    }
    let amount: u16 = rest[..rest.len() - 1].parse().map_err(|_| wrong())?;
    Ok(Alert {
        by,
        before: i64::from(amount) * minutes - clock.num_minutes(),
    })
}

/// Writes an alert as [`read_alert`] reads it.
#[must_use]
pub fn written_alert(alert: Alert, all_day: bool) -> String {
    const DAY: i64 = 24 * 60;
    let by = match alert.by {
        By::Email => "email:",
        By::Notification => "",
    };
    let before = alert.before;
    if all_day || before < 0 {
        let days = before.div_euclid(DAY) + i64::from(before.rem_euclid(DAY) > 0);
        let clock = days * DAY - before;
        return format!("{by}{days}d@{:02}:{:02}", clock / 60, clock % 60);
    }
    let (amount, unit) = match before {
        0 => (0, 'm'),
        _ if before % DAY == 0 => (before / DAY, 'd'),
        _ if before % 60 == 0 => (before / 60, 'h'),
        _ => (before, 'm'),
    };
    format!("{by}{amount}{unit}")
}

/// Reads alerts: `None` for the usual ones.
pub fn read_alerts(all: &[String]) -> Result<Option<Vec<Alert>>, Problem> {
    match all {
        [one] if one == "usual" => Ok(None),
        [one] if one == "none" => Ok(Some(Vec::new())),
        all => Ok(Some(
            all.iter()
                .map(|one| read_alert(one))
                .collect::<Result<_, _>>()?,
        )),
    }
}

/// Finds a color by its name or value.
pub fn read_color(
    colors: &[(&'static str, &'static str)],
    text: &str,
) -> Result<&'static str, Problem> {
    let mut colors = colors.iter();
    let found = colors.find(|(name, value)| {
        name.eq_ignore_ascii_case(text.trim()) || value.eq_ignore_ascii_case(text.trim())
    });
    found
        .map(|(_, value)| *value)
        .ok_or_else(|| Problem::input("Color", text, "Purple, Fern or #8080FF"))
}

fn read_weekdays(text: &str) -> Result<[bool; 7], Problem> {
    let mut ticked = [false; 7];
    for name in text.split([',', ' ']).filter(|name| !name.is_empty()) {
        let day: Weekday = name
            .parse()
            .map_err(|_| Problem::input("On", text, "mon,thu"))?;
        ticked[day.num_days_from_monday() as usize] = true;
    }
    Ok(ticked)
}

impl Fields {
    /// A new event. Without an end it lasts so many minutes, or one day.
    pub fn draft(
        &self,
        minutes: u32,
        zone: Tz,
        colors: &[(&'static str, &'static str)],
    ) -> Result<Draft, Problem> {
        let start = self.start.as_deref();
        let start = start.ok_or_else(|| Problem::Other("When does it start?".to_owned()))?;
        let (day, _) = read_moment("Start", start)?;
        let nine = day.and_time(NaiveTime::MIN) + Duration::hours(9);
        let mut draft = Draft::new(nine, minutes, zone);
        self.apply(&mut draft, minutes, colors)?;
        Ok(draft)
    }

    /// Writes into a form what was said. `minutes` is how long an event of whole
    /// days becomes when it gets a time.
    pub fn apply(
        &self,
        draft: &mut Draft,
        minutes: u32,
        colors: &[(&'static str, &'static str)],
    ) -> Result<(), Problem> {
        for (given, field) in [
            (&self.title, &mut draft.title),
            (&self.place, &mut draft.place),
            (&self.note, &mut draft.note),
            (&self.zone, &mut draft.zone),
        ] {
            if let Some(given) = given {
                field.clone_from(given);
            }
        }
        if let Some(start) = &self.start {
            let (day, time) = read_moment("Start", start)?;
            let day = day.to_string();
            match time {
                None if draft.all_day => draft.set_start(&day, ""),
                None => {
                    draft.all_day = true;
                    draft.end_day.clone_from(&draft.start_day);
                    draft.set_start(&day, "");
                }
                Some(time) if draft.all_day => {
                    let clock =
                        NaiveDateTime::parse_from_str(&format!("{day} {time}"), "%Y-%m-%d %H:%M")
                            .map_err(|_| Problem::input("Start", start, "2027-01-14 18:00"))?;
                    let end = clock + Duration::minutes(i64::from(minutes));
                    draft.all_day = false;
                    draft.set_start(&day, &time);
                    draft.end_day = end.date().to_string();
                    draft.end_time = end.format("%H:%M").to_string();
                }
                Some(time) => draft.set_start(&day, &time),
            }
        }
        if let Some(end) = &self.end {
            let end = end.trim();
            let (day, time) = if !draft.all_day && NaiveTime::parse_from_str(end, "%H:%M").is_ok() {
                // A time alone is on the day it starts.
                (read_day("Start", &draft.start_day)?, Some(end.to_owned()))
            } else {
                read_moment("End", end)?
            };
            if time.is_none() != draft.all_day {
                return Err(Problem::Other(
                    "Start and end must both have a time, or both be whole days.".to_owned(),
                ));
            }
            draft.end_day = day.to_string();
            draft.end_time = time.unwrap_or_default();
        }
        self.apply_repeats(draft)?;
        for email in self.invite.iter().flatten() {
            draft.invite(email)?;
        }
        for email in self.uninvite.iter().flatten() {
            draft.uninvite(email)?;
        }
        if let Some(alerts) = &self.alerts {
            draft.alerts = read_alerts(alerts)?;
        }
        if let Some(color) = &self.color {
            draft.color = match color.as_str() {
                "none" => None,
                color => Some(read_color(colors, color)?.to_owned()),
            };
        }
        Ok(())
    }

    fn apply_repeats(&self, draft: &mut Draft) -> Result<(), Problem> {
        let repeats = &mut draft.repeats;
        if let Some(repeat) = &self.repeat {
            repeats.every = match repeat.as_str() {
                "never" => Rhythm::Never,
                "day" => Rhythm::Day,
                "week" => Rhythm::Week,
                "month" => Rhythm::Month,
                "year" => Rhythm::Year,
                other => {
                    return Err(Problem::input(
                        "Repeat",
                        other,
                        "never, day, week, month or year",
                    ));
                }
            };
        }
        let details = self.interval.is_some()
            || self.on.is_some()
            || self.until.is_some()
            || self.times.is_some();
        if details && matches!(repeats.every, Rhythm::Never | Rhythm::Kept) {
            return Err(Problem::Other(
                "Say how often it repeats as well: day, week, month or year.".to_owned(),
            ));
        }
        if let Some(interval) = self.interval {
            repeats.interval = interval.to_string();
        }
        match (self.on.as_deref(), repeats.every) {
            (None, _) => {}
            (Some(on), Rhythm::Week) => repeats.weekdays = read_weekdays(on)?,
            (Some("date"), Rhythm::Month) => repeats.monthly = Monthly::Date,
            (Some("weekday"), Rhythm::Month) => repeats.monthly = Monthly::Weekday,
            (Some("last-weekday"), Rhythm::Month) => repeats.monthly = Monthly::LastWeekday,
            (Some(on), _) => {
                return Err(Problem::input(
                    "On",
                    on,
                    "mon,thu for weeks, or date, weekday or last-weekday for months",
                ));
            }
        }
        if let Some(until) = &self.until {
            repeats.ends = Ending::On;
            repeats.until.clone_from(until);
        }
        if let Some(times) = self.times {
            repeats.ends = Ending::After;
            repeats.times = times.to_string();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{day, time};
    use crate::{Event, Moment};

    const COLORS: &[(&str, &str)] = &[("Fern", "#3CBB3A")];

    #[expect(clippy::unnecessary_wraps, reason = "every field is optional")]
    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    fn new(fields: &Fields) -> Result<Event, Problem> {
        fields.draft(30, Tz::Europe__Oslo, COLORS)?.event()
    }

    #[test]
    fn an_event_needs_only_a_start() {
        let mut fields = Fields {
            start: some("2027-01-14 18:00"),
            ..Fields::default()
        };
        let event = new(&fields).expect("is fine");
        assert_eq!(event.start, time("2027-01-14 18:00"));
        assert_eq!(event.end, time("2027-01-14 18:30"));
        assert_eq!(event.alerts, None);
        fields.end = some("19:15");
        let end = new(&fields).expect("is fine").end;
        assert_eq!(end, time("2027-01-14 19:15"));
        fields.start = some("2027-01-14");
        assert!(new(&fields).is_err(), "a whole day has no time");
        fields.end = None;
        let event = new(&fields).expect("is fine");
        assert_eq!(event.start, Moment::Day(day("2027-01-14")));
        assert_eq!(event.end, Moment::Day(day("2027-01-15")));
        fields.end = some("2027-01-16");
        assert_eq!(
            new(&fields).expect("is fine").end,
            Moment::Day(day("2027-01-17"))
        );
        fields.end = some("2027-01-16 10:00");
        assert!(new(&fields).is_err());
        assert!(new(&Fields::default()).is_err());
    }

    #[test]
    fn everything_can_be_said() {
        let fields = Fields {
            title: some("Class"),
            start: some("2027-01-14T18:00"),
            end: some("2027-01-14 19:30"),
            zone: some("Asia/Tokyo"),
            place: some("Room 1"),
            note: some("Bring a book"),
            repeat: some("week"),
            interval: Some(2),
            on: some("mon,thu"),
            times: Some(5),
            alerts: Some(vec!["10m".to_owned(), "email:1d".to_owned()]),
            invite: Some(vec!["a@example.org".to_owned(), "b@example.org".to_owned()]),
            uninvite: Some(vec!["A@example.org".to_owned()]),
            color: some("fern"),
            ..Fields::default()
        };
        let event = new(&fields).expect("is fine");
        assert_eq!(event.start.zone(), Some(Tz::Asia__Tokyo));
        assert_eq!(event.length(), Duration::minutes(90));
        assert_eq!((&*event.place, &*event.note), ("Room 1", "Bring a book"));
        let rule = event.repeat.expect("repeats").to_string();
        assert_eq!(rule, "FREQ=WEEKLY;COUNT=5;INTERVAL=2;BYDAY=MO,TH");
        assert_eq!(event.alerts.expect("alerts").len(), 2);
        assert_eq!(event.color.as_deref(), Some("#3CBB3A"));
        assert_eq!(event.people, [crate::Person::new("b@example.org")]);
    }

    #[test]
    fn a_change_leaves_the_rest() {
        let event = new(&Fields {
            title: some("Dinner"),
            start: some("2027-01-14 18:00"),
            end: some("2027-01-14 20:00"),
            ..Fields::default()
        });
        let event = event.expect("is fine");
        let changed = |fields: Fields| {
            let mut draft = Draft::of(&event, Tz::UTC);
            fields.apply(&mut draft, 30, COLORS)?;
            draft.event()
        };
        let later = changed(Fields {
            start: some("2027-01-15 19:00"),
            ..Fields::default()
        });
        let later = later.expect("is fine");
        assert_eq!(
            (&*later.title, later.end),
            ("Dinner", time("2027-01-15 21:00"))
        );
        let whole = changed(Fields {
            start: some("2027-01-15"),
            ..Fields::default()
        });
        assert_eq!(whole.expect("is fine").end, Moment::Day(day("2027-01-16")));
        let wrong = changed(Fields {
            times: Some(3),
            ..Fields::default()
        });
        assert!(wrong.is_err(), "it does not repeat");
    }

    #[test]
    fn alerts_are_written_as_they_are_read() {
        for (text, before, all_day) in [
            ("15m", 15, false),
            ("0m", 0, false),
            ("2h", 120, false),
            ("1d", 1440, false),
            ("1d@09:00", 900, true),
            ("0d@09:00", -540, true),
        ] {
            let alert = read_alert(text).expect("an alert");
            assert_eq!(alert.before, before, "{text}");
            assert_eq!(written_alert(alert, all_day), text);
        }
        let mail = read_alert("email:1w").expect("an alert");
        assert_eq!(written_alert(mail, false), "email:7d");
        for wrong in ["", "15", "m", "15x", "2h@09:00", "1d@9", "-5m", "é"] {
            assert!(read_alert(wrong).is_err(), "{wrong}");
        }
        assert_eq!(read_alerts(&["usual".to_owned()]), Ok(None));
        assert_eq!(read_alerts(&["none".to_owned()]), Ok(Some(Vec::new())));
    }
}
