//! Days, times and repeats as people read them.

use std::fmt::Write;

use accounts_client::AccountInfo;
use calendar_data::{
    Alert, Answer, By, Ends, Event, Every, Moment, Person, Repeat, Role, Told, Tz,
};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};

use crate::{Calendar, Imported, Kind, Shown, View};

/// A day, such as "Thu 14 January 2027".
#[must_use]
pub fn day(day: NaiveDate) -> String {
    day.format("%a %-d %B %Y").to_string()
}

/// A time of the day, such as "18:00".
#[must_use]
pub fn clock(time: NaiveDateTime) -> String {
    time.format("%H:%M").to_string()
}

/// The last day of an event: one of whole days ends on the day after.
#[must_use]
pub fn last_day(event: &Event, zone: Tz) -> NaiveDate {
    let (start, end) = (event.start.seen_in(zone), event.end.seen_in(zone));
    // An event until midnight isn't on the next day.
    let last = (end - Duration::seconds(1)).date();
    last.max(start.date())
}

/// When an event is, as the clock shows it in `zone`.
#[must_use]
pub fn when(event: &Event, zone: Tz) -> String {
    let (start, end) = (event.start.seen_in(zone), event.end.seen_in(zone));
    let first = day(start.date());
    if event.all_day() {
        let last = last_day(event, zone);
        return if last == start.date() {
            format!("{first}, all day")
        } else {
            format!("{first} to {}, all day", day(last))
        };
    }
    let (from, to) = (clock(start), clock(end));
    if start == end {
        format!("{first}, {from}")
    } else if end.date() == start.date() {
        format!("{first}, {from} to {to}")
    } else {
        format!("{first}, {from} to {}, {to}", day(end.date()))
    }
}

/// The time zone of an event, if its clock shows something else there than in
/// `zone`.
#[must_use]
pub fn other_zone(event: &Event, zone: Tz) -> Option<String> {
    let own = event.start.zone()?;
    let there = event.start.clock();
    (there != event.start.seen_in(zone)).then(|| format!("{} in {}", clock(there), own.name()))
}

/// When an event is in the user's second time zone, if that differs.
#[must_use]
pub fn second_zone(event: &Event, zone: Tz, second: Option<Tz>) -> Option<String> {
    let second = second.filter(|second| *second != zone)?;
    event.start.zone()?;
    Some(format!("{} in {}", when(event, second), second.name()))
}

/// The end of a time zone's name, such as "New York".
#[must_use]
pub fn zone_place(zone: Tz) -> String {
    let name = zone.name();
    name.rsplit('/').next().unwrap_or(name).replace('_', " ")
}

/// A weekday's name.
#[must_use]
pub fn weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

/// Which one of the month, such as "second".
#[must_use]
pub fn which(number: i64) -> &'static str {
    match number {
        1 => "first",
        2 => "second",
        3 => "third",
        4 => "fourth",
        _ => "last",
    }
}

/// How an event repeats, such as "Every 2 weeks on Tuesday, 10 times".
#[must_use]
pub fn repeats(repeat: &Repeat, start: Moment) -> String {
    let unit = match repeat.every {
        Every::Day => "day",
        Every::Week => "week",
        Every::Month => "month",
        Every::Year => "year",
    };
    let mut words = match repeat.interval {
        0 | 1 => format!("Every {unit}"),
        many => format!("Every {many} {unit}s"),
    };
    let position = repeat.other.iter().find(|(name, _)| name == "BYSETPOS");
    let position = position.and_then(|(_, value)| value.parse::<i64>().ok());
    let days: Vec<String> = repeat
        .weekdays
        .iter()
        .map(|one| match (i64::from(one.which), position) {
            (0, None) => weekday(one.day).to_owned(),
            (0, Some(number)) | (number, _) => {
                format!("the {} {}", which(number), weekday(one.day))
            }
        })
        .collect();
    let dates: Vec<String> = repeat
        .month_days
        .iter()
        .map(|date| match date {
            -1 => "the last day".to_owned(),
            date => format!("day {date}"),
        })
        .collect();
    let on = [days, dates].concat();
    if !on.is_empty() {
        let _ = write!(words, " on {}", listed(&on));
    }
    // More than this app has words for.
    if repeat
        .other
        .iter()
        .any(|(name, _)| !["BYSETPOS", "WKST", "BYMONTH"].contains(&name.as_str()))
    {
        words.push_str(", by a rule of its own");
    }
    match repeat.ends {
        Ends::Never => {}
        Ends::After(1) => words.push_str(", once"),
        Ends::After(times) => {
            let _ = write!(words, ", {times} times");
        }
        Ends::Until(until) => {
            let last = until.seen_in(start.zone().unwrap_or(Tz::UTC)).date();
            let _ = write!(words, ", until {}", day(last));
        }
    }
    words
}

/// Several things in one sentence: "a, b and c".
#[must_use]
pub fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

/// An alert, such as "1 day before at 09:00, by email".
#[must_use]
pub fn alert(alert: Alert, all_day: bool) -> String {
    const DAY: i64 = 24 * 60;
    let mut words = if all_day {
        // Whole days start at midnight, which is no time to be told anything.
        let days = alert.before.div_euclid(DAY) + i64::from(alert.before.rem_euclid(DAY) > 0);
        let minutes = days * DAY - alert.before;
        let time = format!("{:02}:{:02}", minutes / 60, minutes % 60);
        match days {
            0 => format!("On the day at {time}"),
            1 => format!("1 day before at {time}"),
            days if days > 0 => format!("{days} days before at {time}"),
            -1 => format!("1 day after at {time}"),
            days => format!("{} days after at {time}", -days),
        }
    } else {
        alert.to_string()
    };
    if alert.by == By::Email {
        words.push_str(", by email");
    }
    words
}

/// Several alerts, or "None".
#[must_use]
pub fn alerts(all: &[Alert], all_day: bool) -> String {
    if all.is_empty() {
        return "None".to_owned();
    }
    let words: Vec<String> = all.iter().map(|one| alert(*one, all_day)).collect();
    words.join("; ")
}

/// What someone answered.
#[must_use]
pub fn answer(answer: Answer) -> &'static str {
    match answer {
        Answer::None => "no answer",
        Answer::Yes => "yes",
        Answer::Maybe => "maybe",
        Answer::No => "no",
    }
}

/// Someone at an event, such as "Contact A (a@example.org), optional: yes".
#[must_use]
pub fn person(person: &Person) -> String {
    let name = match &person.name {
        Some(name) if !name.is_empty() && *name != person.email => {
            format!("{name} ({})", person.email)
        }
        _ => person.email.clone(),
    };
    let optional = if person.optional { ", optional" } else { "" };
    format!("{name}{optional}: {}", answer(person.answer))
}

fn addresses(people: &[Person]) -> String {
    let addresses: Vec<String> = people.iter().map(|one| one.email.clone()).collect();
    listed(&addresses)
}

/// Who gets which email about a change, a sentence for each kind.
#[must_use]
pub fn told(told: &Told) -> Vec<String> {
    let kinds = [
        (&told.invited, "an invitation by email"),
        (&told.updated, "an email about the change"),
        (&told.withdrawn, "an email that the invitation is withdrawn"),
    ];
    let kinds = kinds.into_iter().filter(|(people, _)| !people.is_empty());
    kinds
        .map(|(people, what)| {
            let get = if people.len() == 1 { "gets" } else { "get" };
            format!("{} {get} {what}.", addresses(people))
        })
        .collect()
}

/// Who gets an email when an event is deleted, if anyone does.
#[must_use]
pub fn told_of_deletion(shown: &Shown) -> Option<String> {
    let event = &shown.entry.event;
    match shown.entry.role {
        Role::Host => {
            let people = Told::of(Some(event), None).withdrawn;
            let get = if people.len() == 1 { "gets" } else { "get" };
            let who = addresses(&people);
            (!people.is_empty()).then(|| format!("{who} {get} an email that it is cancelled."))
        }
        Role::Guest(Answer::Yes | Answer::Maybe) if !event.is_over() && !event.cancelled => {
            let organizer = &event.organizer.as_ref()?.email;
            Some(format!(
                "{organizer} gets an email that you are not coming."
            ))
        }
        _ => None,
    }
}

/// The title of an event, also of one that has none.
#[must_use]
pub fn title(event: &Event) -> &str {
    if event.title.trim().is_empty() {
        "(no title)"
    } else {
        &event.title
    }
}

/// What became of an import, in a sentence or two.
#[must_use]
pub fn imported(imported: &Imported) -> String {
    let events = |count: usize| match count {
        1 => "1 event".to_owned(),
        count => format!("{count} events"),
    };
    let mut words = format!("Imported {}.", events(imported.added));
    if imported.without_people > 0 {
        let _ = write!(
            words,
            " {} had people, who were left out.",
            events(imported.without_people)
        );
    }
    if !imported.left_out.is_empty() {
        let left_out = events(imported.left_out.len());
        let _ = write!(words, " {left_out} could not be imported.");
    }
    words
}

/// Where an export is, and what isn't in it.
#[must_use]
pub fn exported(path: &str, unreadable: usize) -> String {
    match unreadable {
        0 => format!("Saved as {path}."),
        1 => format!("Saved as {path}, without 1 event that can't be read."),
        many => format!("Saved as {path}, without {many} events that can't be read."),
    }
}

/// What kind of calendar it is, in a few words.
#[must_use]
pub fn kind(calendar: &Calendar) -> String {
    match (calendar.kind, &calendar.owner) {
        (Kind::Own, _) => "Your calendar".to_owned(),
        (Kind::Shared, Some(owner)) => format!("Shared by {owner}"),
        (Kind::Shared, None) => "Shared with you".to_owned(),
        (Kind::Followed, _) => "Followed from a link".to_owned(),
        (Kind::Holidays, _) => "Public holidays".to_owned(),
    }
}

/// What a calendar is, and whether new events go there.
#[must_use]
pub fn about(calendar: &Calendar) -> String {
    let kind = kind(calendar);
    if calendar.is_default {
        format!("{kind}, for new events")
    } else {
        kind
    }
}

/// The heading of a view, such as "11 to 17 January 2027".
#[must_use]
pub fn heading(view: View, day: NaiveDate, starts: Weekday) -> String {
    let (first, last) = view.days(day, starts);
    match view {
        View::Day => self::day(day),
        View::Month => day.format("%B %Y").to_string(),
        View::ThreeDays | View::WorkWeek | View::Week => {
            let from = if first.month() == last.month() {
                first.format("%-d")
            } else if first.year() == last.year() {
                first.format("%-d %B")
            } else {
                first.format("%-d %B %Y")
            };
            format!("{from} to {}", last.format("%-d %B %Y"))
        }
    }
}

/// What is under an account's name: its service, and its address if the name
/// is another.
#[must_use]
pub fn service(account: &AccountInfo) -> String {
    let service = account.service.name();
    if account.name == account.email {
        service.to_owned()
    } else {
        format!("{service}, {}", account.email)
    }
}

/// Where a calendar is, in one line. Two accounts can both have a "Personal".
#[must_use]
pub fn calendar_in(calendar: &Calendar, of: &AccountInfo) -> String {
    format!("{}, in {}", calendar.name, of.title())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{day as date, shown, time};

    #[test]
    fn times_are_as_the_clock_shows_them() {
        let event = |from: &str, to: &str| shown("x", time(from), time(to)).entry.event;
        let one = event("2027-01-14 18:00", "2027-01-14 20:00");
        let oslo = Tz::Europe__Oslo;
        assert_eq!(when(&one, oslo), "Thu 14 January 2027, 18:00 to 20:00");
        assert_eq!(other_zone(&one, oslo), None);
        assert_eq!(second_zone(&one, oslo, None), None);
        assert_eq!(second_zone(&one, oslo, Some(oslo)), None);
        assert_eq!(
            second_zone(&one, oslo, Some(Tz::America__New_York)).as_deref(),
            Some("Thu 14 January 2027, 12:00 to 14:00 in America/New_York")
        );
        assert_eq!(zone_place(Tz::America__New_York), "New York");
        let tokyo = Tz::Asia__Tokyo;
        assert_eq!(when(&one, tokyo), "Fri 15 January 2027, 02:00 to 04:00");
        let there = other_zone(&one, tokyo);
        assert_eq!(there.as_deref(), Some("18:00 in Europe/Oslo"));

        let night = event("2027-01-14 22:00", "2027-01-15 02:00");
        assert_eq!(
            when(&night, oslo),
            "Thu 14 January 2027, 22:00 to Fri 15 January 2027, 02:00"
        );
        assert_eq!(last_day(&night, oslo), date("2027-01-15"));
        let to_midnight = event("2027-01-14 22:00", "2027-01-15 00:00");
        assert_eq!(last_day(&to_midnight, oslo), date("2027-01-14"));
        let moment = event("2027-01-14 22:00", "2027-01-14 22:00");
        assert_eq!(when(&moment, oslo), "Thu 14 January 2027, 22:00");
    }

    #[test]
    fn whole_days_end_on_their_last_day() {
        let event = |to: &str| {
            let (start, end) = (date("2027-01-15"), date(to));
            shown("x", Moment::Day(start), Moment::Day(end)).entry.event
        };
        let one = event("2027-01-16");
        assert_eq!(when(&one, Tz::Asia__Tokyo), "Fri 15 January 2027, all day");
        assert_eq!(
            when(&event("2027-01-17"), Tz::UTC),
            "Fri 15 January 2027 to Sat 16 January 2027, all day"
        );
    }

    #[test]
    fn rules_have_words() {
        let start = time("2027-01-14 18:00");
        for (rule, words) in [
            ("FREQ=DAILY", "Every day"),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH;COUNT=10",
                "Every 2 weeks on Tuesday and Thursday, 10 times",
            ),
            ("FREQ=MONTHLY;BYDAY=-1FR", "Every month on the last Friday"),
            (
                "FREQ=MONTHLY;BYDAY=TH;BYSETPOS=2",
                "Every month on the second Thursday",
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=1,-1",
                "Every month on day 1 and the last day",
            ),
            (
                "FREQ=YEARLY;UNTIL=20281231T225959Z",
                "Every year, until Sun 31 December 2028",
            ),
            (
                "FREQ=YEARLY;BYWEEKNO=20",
                "Every year, by a rule of its own",
            ),
        ] {
            assert_eq!(repeats(&rule.parse().expect("a rule"), start), words);
        }
    }

    #[test]
    fn alerts_of_whole_days_have_a_time() {
        let words = |before| alert(Alert::notification(before), true);
        assert_eq!(words(-540), "On the day at 09:00");
        assert_eq!(words(900), "1 day before at 09:00");
        assert_eq!(words(1440), "1 day before at 00:00");
        assert_eq!(words(2 * 1440 - 1050), "2 days before at 17:30");
        assert_eq!(words(-1440 - 60), "1 day after at 01:00");
        let mail = Alert {
            by: By::Email,
            before: 1440,
        };
        assert_eq!(alert(mail, false), "1 day before, by email");
    }

    #[test]
    fn it_is_said_who_gets_an_email() {
        let mut shown = shown("Call", time("2037-01-14 18:00"), time("2037-01-14 19:00"));
        assert_eq!(told_of_deletion(&shown), None);
        let before = shown.entry.event.clone();
        let mut after = before.clone();
        after.people = ["a@example.org", "b@example.org"].map(Person::new).to_vec();
        assert_eq!(
            told(&Told::of(Some(&before), Some(&after))),
            ["a@example.org and b@example.org get an invitation by email."]
        );
        let mut later = after.clone();
        later.people.remove(0);
        later.title = "Longer call".to_owned();
        assert_eq!(
            told(&Told::of(Some(&after), Some(&later))),
            [
                "b@example.org gets an email about the change.",
                "a@example.org gets an email that the invitation is withdrawn."
            ]
        );
        (shown.entry.event, shown.entry.role) = (later, Role::Host);
        assert_eq!(
            told_of_deletion(&shown).as_deref(),
            Some("b@example.org gets an email that it is cancelled.")
        );
        shown.entry.event.organizer = Some(Person::new("c@example.org"));
        shown.entry.role = Role::Guest(Answer::Maybe);
        assert_eq!(
            told_of_deletion(&shown).as_deref(),
            Some("c@example.org gets an email that you are not coming.")
        );
        shown.entry.role = Role::Guest(Answer::No);
        assert_eq!(told_of_deletion(&shown), None);
    }

    #[test]
    fn headings_leave_out_what_is_the_same() {
        let week = |day: &str| heading(View::Week, date(day), Weekday::Mon);
        assert_eq!(week("2027-01-14"), "11 to 17 January 2027");
        assert_eq!(week("2027-01-31"), "25 to 31 January 2027");
        assert_eq!(week("2027-03-31"), "29 March to 4 April 2027");
        assert_eq!(week("2027-01-01"), "28 December 2026 to 3 January 2027");
        let month = heading(View::Month, date("2027-01-14"), Weekday::Mon);
        assert_eq!(month, "January 2027");
        let three = heading(View::ThreeDays, date("2027-01-30"), Weekday::Mon);
        assert_eq!(three, "30 January to 1 February 2027");
        let work = heading(View::WorkWeek, date("2027-01-14"), Weekday::Mon);
        assert_eq!(work, "11 to 15 January 2027");
    }
}
