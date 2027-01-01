//! What the people of an event are told by email: who is told what, the words,
//! and the calendar file that their calendar reads (iTIP, RFC 5546).

use chrono::{Datelike, Duration, Utc};
use chrono_tz::Tz;

use crate::file::whole;
use crate::{Answer, Component, Event, Moment, Person, Property};

/// Who is told what when an event is added, changed or deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// They get an invitation.
    pub invited: Vec<Person>,
    /// They are told what changed.
    pub updated: Vec<Person>,
    /// They are told that they needn't come, or that it is cancelled.
    pub withdrawn: Vec<Person>,
}

impl Told {
    /// Compares an event as it was with what it becomes. `None` stands for an
    /// event that isn't there. Nobody is told that an event which is over was
    /// deleted.
    #[must_use]
    pub fn of(before: Option<&Event>, after: Option<&Event>) -> Self {
        let people = |event: Option<&Event>| event.map_or_else(Vec::new, |one| one.people.clone());
        let (old, new) = (people(before), people(after));
        if after.is_none() && before.is_some_and(Event::is_over) {
            return Self::default();
        }
        let is_in = |list: &[Person], one: &Person| list.iter().any(|other| other.is(&one.email));
        let changed = before
            .zip(after)
            .is_some_and(|(before, after)| concerns_people(before, after));
        let (known, invited): (Vec<_>, Vec<_>) = new.iter().cloned().partition(|p| is_in(&old, p));
        Self {
            invited,
            updated: if changed { known } else { Vec::new() },
            withdrawn: old.into_iter().filter(|one| !is_in(&new, one)).collect(),
        }
    }

    /// Whether nobody is told anything.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.invited.is_empty() && self.updated.is_empty() && self.withdrawn.is_empty()
    }
}

impl Person {
    /// Someone to invite.
    #[must_use]
    pub fn new(email: impl Into<String>) -> Self {
        Self {
            email: email.into(),
            name: None,
            optional: false,
            answer: Answer::None,
            token: None,
        }
    }

    /// Whether this is their address.
    #[must_use]
    pub fn is(&self, email: &str) -> bool {
        self.email.eq_ignore_ascii_case(email)
    }
}

/// Whether an event takes place at other times now, so that everyone has to
/// answer again.
#[must_use]
pub fn is_at_other_times(before: &Event, after: &Event) -> bool {
    let repeat = |event: &Event| {
        let repeat = event.repeat.clone();
        repeat.map(|repeat| repeat.settled(event.start))
    };
    (before.start, before.end) != (after.start, after.end) || repeat(before) != repeat(after)
}

/// Whether the people of an event have to know about a change.
#[must_use]
pub fn concerns_people(before: &Event, after: &Event) -> bool {
    let words = |event: &Event| {
        [&event.title, &event.place, &event.note].map(|text| text.trim().to_owned())
    };
    is_at_other_times(before, after)
        || words(before) != words(after)
        || before.call() != after.call()
}

/// An email about an event, with its calendar file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Letter {
    /// Its subject.
    pub subject: String,
    /// Its text.
    pub text: String,
    /// The calendar file.
    pub file: String,
    /// What kind of file it is, such as `text/calendar; method=REQUEST`.
    pub mime_type: String,
}

impl Letter {
    /// Invites people. `extra` are lines that only the service itself reads.
    #[must_use]
    pub fn invitation(event: &Event, extra: &[Property]) -> Self {
        let what = title(event);
        Self::new(
            "REQUEST",
            format!("Invitation: {what}, {}", when(event)),
            format!("You are invited to {what}.\n\n{}", details(event)),
            request(event, extra),
        )
    }

    /// Tells people what changed.
    #[must_use]
    pub fn update(before: &Event, event: &Event, extra: &[Property]) -> Self {
        let what = if event.replaces.is_some() {
            "One date of this event was changed."
        } else if event.repeat.is_some() {
            "All dates of this event were changed."
        } else {
            "This event was changed."
        };
        Self::new(
            "REQUEST",
            format!("Changed: {}, {}", title(event), when(event)),
            format!("{what}\n\n{}", changes(before, event)),
            request(event, extra),
        )
    }

    /// Tells people that an event is cancelled, or that they needn't come.
    #[must_use]
    pub fn cancellation(event: &Event, people: &[Person], extra: &[Property]) -> Self {
        let mut short = brief(event);
        short.properties.retain(|line| line.name != "EXDATE");
        let addresses = people.iter();
        let mailto = |one: &Person| Property::new("ATTENDEE", format!("mailto:{}", one.email));
        short.properties.extend(addresses.map(mailto));
        short.properties.extend_from_slice(extra);
        let what = title(event);
        let text = if event.replaces.is_some() {
            format!("One date of {what} was cancelled.")
        } else {
            format!("{what} was cancelled.")
        };
        Self::new(
            "CANCEL",
            format!("Cancelled: {what}, {}", when(event)),
            format!("{text}\n\nWhen: {}", when(event)),
            whole("CANCEL", &[], &[event], vec![short]),
        )
    }

    /// Answers an invitation, as `me`.
    #[must_use]
    pub fn answer(event: &Event, me: &str, answer: Answer, extra: &[Property]) -> Self {
        let mut short = brief(event);
        let says = Property::new("ATTENDEE", format!("mailto:{me}"));
        let says = says.with("PARTSTAT", answer.partstat());
        short.properties.push(says);
        short.properties.extend_from_slice(extra);
        let what = title(event);
        let (word, text) = match answer {
            Answer::Yes => ("Yes", format!("{me} comes to {what}.")),
            Answer::Maybe => ("Maybe", format!("{me} may come to {what}.")),
            Answer::No => ("No", format!("{me} doesn't come to {what}.")),
            Answer::None => ("Not decided", format!("{me} hasn't decided about {what}.")),
        };
        Self::new(
            "REPLY",
            format!("{word}: {what}, {}", when(event)),
            text,
            whole("REPLY", &[], &[event], vec![short]),
        )
    }

    fn new(method: &str, subject: String, text: String, file: String) -> Self {
        Self {
            subject,
            text,
            file,
            mime_type: format!("text/calendar; method={method}"),
        }
    }
}

/// The whole event, without what is only the organizer's.
fn request(event: &Event, extra: &[Property]) -> String {
    let mut sent = event.clone();
    sent.alerts = None;
    sent.color = None;
    sent.other.retain(|line| line.name != "COMMENT");
    sent.other.extend_from_slice(extra);
    sent.stamp = Utc::now();
    let mut component = sent.component();
    // Every invitation must have one.
    if component.get("SUMMARY").is_none() {
        component.properties.push(Property::new("SUMMARY", ""));
    }
    for line in &mut component.properties {
        if line.name == "ATTENDEE" {
            *line = line.clone().with("RSVP", "TRUE");
        }
    }
    whole("REQUEST", &[], &[event], vec![component])
}

/// Only what tells which event it is.
fn brief(event: &Event) -> Component {
    const KEPT: &[&str] = &[
        "UID",
        "DTSTAMP",
        "DTSTART",
        "DTEND",
        "SEQUENCE",
        "RECURRENCE-ID",
        "ORGANIZER",
        "RRULE",
        "EXDATE",
        "LOCATION",
        "SUMMARY",
    ];
    let mut stamped = event.clone();
    stamped.stamp = Utc::now();
    let mut component = stamped.component();
    component.components.clear();
    let is_kept = |line: &Property| KEPT.contains(&line.name.as_str());
    component.properties.retain(is_kept);
    component
}

fn title(event: &Event) -> &str {
    if event.title.trim().is_empty() {
        "an event without a title"
    } else {
        event.title.trim()
    }
}

/// When it is, as its organizer sees it. Readers may be anywhere, so the time
/// zone is there too.
fn when(event: &Event) -> String {
    let day = |moment: Moment| {
        let clock = moment.clock();
        format!("{} {}", clock.format("%A"), clock.day()) + &clock.format(" %B %Y").to_string()
    };
    let (start, end) = (event.start, event.end);
    if event.all_day() {
        let last = end.at(end.clock() - Duration::days(1));
        if last == start {
            return day(start);
        }
        return format!("{} to {}", day(start), day(last));
    }
    let time = |moment: Moment| moment.clock().format("%H:%M").to_string();
    let end = start
        .zone()
        .map_or(end, |zone| Moment::Time(end.seen_in(zone), zone));
    let until = if end == start {
        String::new()
    } else if end.clock().date() == start.clock().date() {
        format!(" to {}", time(end))
    } else {
        format!(" to {}, {}", day(end), time(end))
    };
    let zone = start.zone().unwrap_or(Tz::UTC);
    format!("{}, {}{until} ({})", day(start), time(start), zone.name())
}

/// What an event says, a line for each.
fn facts(event: &Event) -> [(&'static str, String); 5] {
    [
        ("Title", event.title.trim().to_owned()),
        ("When", when(event)),
        ("Where", event.place.trim().to_owned()),
        ("Video call", event.call().unwrap_or_default()),
        ("Note", event.note.trim().to_owned()),
    ]
}

fn details(event: &Event) -> String {
    let said = facts(event).into_iter().skip(1);
    let said = said.filter(|(_, text)| !text.is_empty());
    let lines: Vec<String> = said.map(|(name, text)| format!("{name}: {text}")).collect();
    lines.join("\n")
}

fn changes(before: &Event, event: &Event) -> String {
    let mut lines = Vec::new();
    for ((name, old), (_, new)) in facts(before).into_iter().zip(facts(event)) {
        if old == new {
            continue;
        }
        let new = if new.is_empty() { "removed" } else { &new };
        lines.push(format!("{name}: {new}"));
    }
    if before.repeat != event.repeat {
        lines.push("It repeats in another way now.".to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDateTime;

    use super::*;
    use crate::read_file;

    fn time(text: &str) -> Moment {
        let clock = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time");
        Moment::Time(clock, Tz::Europe__Oslo)
    }

    fn dinner() -> Event {
        let (start, end) = (time("2027-01-14 18:00"), time("2027-01-14 20:00"));
        let mut event = Event::new("a@example.org".to_owned(), start, end);
        event.title = "Dinner".to_owned();
        event.place = "The place".to_owned();
        event.note = "Bring cake".to_owned();
        event.color = Some("#EC3E7C".to_owned());
        event.alerts = Some(vec![crate::Alert::notification(10)]);
        event.organizer = Some(Person::new("host@example.org"));
        event.people = vec![
            Person::new("one@example.org"),
            Person::new("two@example.org"),
        ];
        event
    }

    fn names(people: &[Person]) -> Vec<&str> {
        people.iter().map(|one| &*one.email).collect()
    }

    #[test]
    fn everyone_is_told_what_concerns_them() {
        let before = dinner();
        assert!(Told::of(Some(&before), Some(&before)).is_empty());
        assert_eq!(Told::of(None, Some(&before)).invited.len(), 2);
        assert_eq!(Told::of(Some(&before), None).withdrawn.len(), 2);

        let mut after = before.clone();
        after.people[0] = Person::new("three@example.org");
        after.people[1].email = "TWO@example.org".to_owned();
        let told = Told::of(Some(&before), Some(&after));
        assert_eq!(names(&told.invited), ["three@example.org"]);
        assert_eq!(names(&told.withdrawn), ["one@example.org"]);
        assert!(told.updated.is_empty());

        // Only the organizer has the color and alerts.
        after.color = None;
        after.alerts = None;
        assert!(Told::of(Some(&before), Some(&after)).updated.is_empty());
        after.place = "Elsewhere".to_owned();
        let told = Told::of(Some(&before), Some(&after));
        assert_eq!(names(&told.updated), ["TWO@example.org"]);
        assert!(!is_at_other_times(&before, &after));
        after.end = time("2027-01-14 21:00");
        assert!(is_at_other_times(&before, &after));
    }

    #[test]
    fn an_invitation_can_be_read_by_a_calendar_and_by_a_person() {
        let event = dinner();
        let extra = [Property::new("X-SERVICE", "yes")];
        let letter = Letter::invitation(&event, &extra);
        assert_eq!(
            letter.subject,
            "Invitation: Dinner, Thursday 14 January 2027, 18:00 to 20:00 (Europe/Oslo)"
        );
        assert_eq!(
            letter.text,
            "You are invited to Dinner.\n\n\
             When: Thursday 14 January 2027, 18:00 to 20:00 (Europe/Oslo)\n\
             Where: The place\nNote: Bring cake"
        );
        assert_eq!(letter.mime_type, "text/calendar; method=REQUEST");
        for there in [
            "METHOD:REQUEST",
            "BEGIN:VTIMEZONE",
            "X-SERVICE:yes",
            "RSVP=TRUE",
        ] {
            // Long lines go on in the next one.
            let file = letter.file.replace("\r\n ", "");
            assert!(file.contains(there), "{there}: {file}");
        }
        // What is only the organizer's stays with them.
        for own in ["VALARM", "COLOR", "EC3E7C"] {
            assert!(!letter.file.contains(own), "{own}");
        }
        let read = read_file(&letter.file, Tz::UTC).expect("reads").events;
        assert_eq!((read[0].start, read[0].people.len()), (event.start, 2));
    }

    #[test]
    fn a_change_says_only_what_changed() {
        let before = dinner();
        let mut after = before.clone();
        after.place.clear();
        after.end = time("2027-01-15 01:00");
        let letter = Letter::update(&before, &after, &[]);
        assert_eq!(
            letter.text,
            "This event was changed.\n\nWhen: Thursday 14 January 2027, 18:00 to \
             Friday 15 January 2027, 01:00 (Europe/Oslo)\nWhere: removed"
        );
    }

    #[test]
    fn a_cancellation_names_only_who_gets_it() {
        let event = dinner();
        let letter = Letter::cancellation(&event, &event.people[..1], &[]);
        assert!(letter.subject.starts_with("Cancelled: Dinner, Thursday"));
        assert!(letter.file.contains("METHOD:CANCEL"));
        assert!(letter.file.contains("mailto:one@example.org"));
        for private in ["two@example.org", "Bring cake"] {
            assert!(!letter.file.contains(private), "{private}");
        }
    }

    #[test]
    fn an_answer_says_nothing_about_the_others() {
        let event = dinner();
        for (answer, word) in [
            (Answer::Yes, "ACCEPTED"),
            (Answer::Maybe, "TENTATIVE"),
            (Answer::No, "DECLINED"),
        ] {
            let letter = Letter::answer(&event, "one@example.org", answer, &[]);
            assert!(letter.file.contains("METHOD:REPLY"));
            assert!(
                letter
                    .file
                    .contains(&format!("PARTSTAT={word}:mailto:one@"))
            );
            assert!(!letter.file.contains("two@example.org"));
        }
        let letter = Letter::answer(&event, "one@example.org", Answer::Yes, &[]);
        assert_eq!(letter.text, "one@example.org comes to Dinner.");
    }

    #[test]
    fn whole_days_are_said_without_a_time() {
        let mut event = dinner();
        let day = |day| Moment::Day(chrono::NaiveDate::from_ymd_opt(2027, 1, day).expect("a day"));
        (event.start, event.end) = (day(14), day(15));
        assert_eq!(when(&event), "Thursday 14 January 2027");
        event.end = day(17);
        assert_eq!(
            when(&event),
            "Thursday 14 January 2027 to Saturday 16 January 2027"
        );
    }
}
