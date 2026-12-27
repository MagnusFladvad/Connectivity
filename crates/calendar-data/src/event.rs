//! An event, and how calendar files describe it.

use chrono::{DateTime, Duration, SubsecRound, Utc};
use chrono_tz::Tz;

use crate::alert::minutes_before;
use crate::text::{Component, Property, unescaped};
use crate::{Alert, By, DataError, Moment, Repeat};

/// What someone answered to an invitation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    /// Nothing yet.
    #[default]
    None,
    /// They come.
    Yes,
    /// They may come.
    Maybe,
    /// They don't come.
    No,
}

impl Answer {
    /// As calendar files say it.
    #[must_use]
    pub fn partstat(self) -> &'static str {
        match self {
            Self::None => "NEEDS-ACTION",
            Self::Yes => "ACCEPTED",
            Self::Maybe => "TENTATIVE",
            Self::No => "DECLINED",
        }
    }
}

/// Who the user is in an event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// Nobody else is part of it.
    #[default]
    Alone,
    /// They invite.
    Host,
    /// They are invited, and answered this.
    Guest(Answer),
    /// It is between other people, as in a calendar that someone shares.
    Onlooker,
}

/// Someone who is invited, or who invites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// Their address.
    pub email: String,
    /// Their name, if it is known.
    pub name: Option<String>,
    /// Whether they needn't come.
    pub optional: bool,
    /// What they answered.
    pub answer: Answer,
    /// How the service names them in its answers.
    pub token: Option<String>,
}

/// An event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Names the event, and all its repeats, in every calendar.
    pub uid: String,
    /// When it was written.
    pub stamp: DateTime<Utc>,
    /// When it starts.
    pub start: Moment,
    /// When it is over. For whole days, the day after the last one.
    pub end: Moment,
    /// Its title.
    pub title: String,
    /// Where it is.
    pub place: String,
    /// A note.
    pub note: String,
    /// How it repeats.
    pub repeat: Option<Repeat>,
    /// The starts of repeats that are left out.
    pub except: Vec<Moment>,
    /// The start of the repeat that this event is there instead of.
    pub replaces: Option<Moment>,
    /// Counts up with every change that concerns the people invited.
    pub sequence: Option<u32>,
    /// Who invites.
    pub organizer: Option<Person>,
    /// Who is invited.
    pub people: Vec<Person>,
    /// Whether it was called off.
    pub cancelled: bool,
    /// Its own color, such as `#EC3E7C`.
    pub color: Option<String>,
    /// Its alerts. `None` means what is usual in its calendar.
    pub alerts: Option<Vec<Alert>>,
    /// What this app shows nothing about, kept as it is.
    pub other: Vec<Property>,
}

/// The properties an [`Event`] holds in fields of its own.
const OWN: &[&str] = &[
    "UID",
    "DTSTAMP",
    "DTSTART",
    "DTEND",
    "DURATION",
    "SUMMARY",
    "LOCATION",
    "DESCRIPTION",
    "RRULE",
    "EXDATE",
    "RECURRENCE-ID",
    "SEQUENCE",
    "ORGANIZER",
    "ATTENDEE",
    "STATUS",
    "COLOR",
];

impl Event {
    /// An event with a new name in the world, from `start` to `end`.
    #[must_use]
    pub fn new(uid: String, start: Moment, end: Moment) -> Self {
        Self {
            uid,
            stamp: Utc::now().trunc_subsecs(0),
            start,
            end,
            title: String::new(),
            place: String::new(),
            note: String::new(),
            repeat: None,
            except: Vec::new(),
            replaces: None,
            sequence: Some(0),
            organizer: None,
            people: Vec::new(),
            cancelled: false,
            color: None,
            alerts: None,
            other: Vec::new(),
        }
    }

    /// Whether it lasts whole days.
    #[must_use]
    pub fn all_day(&self) -> bool {
        self.start.is_day()
    }

    /// How long it lasts.
    #[must_use]
    pub fn length(&self) -> Duration {
        self.end.instant(Tz::UTC) - self.start.instant(Tz::UTC)
    }

    /// Whether people other than the user are part of it.
    #[must_use]
    pub fn has_people(&self) -> bool {
        self.organizer.is_some() || !self.people.is_empty()
    }

    /// Whether it is over, and doesn't repeat.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.repeat.is_none() && self.end.instant(Tz::UTC) < Utc::now()
    }

    /// Checks what no service would take.
    pub fn check(&self) -> Result<(), DataError> {
        let backwards = self.length() < Duration::zero();
        if backwards
            || self.start.is_day() != self.end.is_day()
            || (self.all_day() && self.length().is_zero())
        {
            return Err(DataError::EndsFirst);
        }
        Ok(())
    }

    /// The address of a video call, from the service's own field or in the
    /// text of the event.
    #[must_use]
    pub fn call(&self) -> Option<String> {
        const HOSTS: &[&str] = &[
            "meet.proton.me",
            "zoom.us",
            "meet.google.com",
            "teams.microsoft.com",
            "teams.live.com",
            "meet.jit.si",
            "webex.com",
        ];
        let own = self
            .other
            .iter()
            .find(|property| property.name == "X-PM-CONFERENCE-URL")
            .map(|property| unescaped(&property.value));
        let words = [&self.place, &self.note]
            .into_iter()
            .flat_map(|text| text.split([' ', '\n', '<', '>', '"', '(', ')']))
            .map(str::to_owned);
        own.into_iter().chain(words).find(|word| {
            let Some(rest) = word.strip_prefix("https://") else {
                return false;
            };
            let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
            // `https://zoom.us@example.org` leads elsewhere.
            HOSTS.iter().any(|known| {
                host == *known
                    || host
                        .strip_suffix(known)
                        .is_some_and(|before| before.ends_with('.'))
            }) && !rest.split('/').next().unwrap_or_default().contains('@')
        })
    }

    /// Reads an event of a file. A time without a zone is in `zone`.
    pub fn read(component: &Component, zone: Tz) -> Result<Self, DataError> {
        let moment = |name: &str| {
            let property = component.get(name);
            property
                .map(|p| Moment::read(p, &p.value, zone))
                .transpose()
        };
        let text = |name: &str| {
            let property = component.get(name);
            property.map_or_else(String::new, |p| unescaped(&p.value))
        };
        let uid = text("UID");
        if uid.is_empty() {
            return Err(DataError::Missing("UID"));
        }
        let start = moment("DTSTART")?.ok_or(DataError::Missing("start"))?;
        let end = match (moment("DTEND")?, component.get("DURATION")) {
            (Some(end), _) => end,
            (None, Some(length)) => {
                // Written as an alert's trigger is, which counts backwards.
                let minutes = Duration::minutes(-minutes_before(&length.value)?);
                start.at(start.clock() + minutes)
            }
            (None, None) if start.is_day() => start.at(start.clock() + Duration::days(1)),
            (None, None) => start,
        };
        let mut except = Vec::new();
        for property in component.properties.iter().filter(|p| p.name == "EXDATE") {
            for value in property.value.split(',') {
                except.push(Moment::read(property, value, zone)?);
            }
        }
        let repeat = component.get("RRULE");
        let people = component.properties.iter().filter(|p| p.name == "ATTENDEE");
        let mut event = Self {
            uid,
            stamp: moment("DTSTAMP")
                .ok()
                .flatten()
                .map_or_else(Utc::now, |stamp| stamp.instant(Tz::UTC))
                .trunc_subsecs(0),
            start,
            end,
            title: text("SUMMARY"),
            place: text("LOCATION"),
            note: text("DESCRIPTION"),
            repeat: repeat.map(|p| p.value.parse()).transpose()?,
            except,
            replaces: moment("RECURRENCE-ID")?,
            sequence: component
                .get("SEQUENCE")
                .and_then(|p| p.value.trim().parse().ok()),
            organizer: component.get("ORGANIZER").map(person),
            people: people.map(person).collect(),
            cancelled: component
                .get("STATUS")
                .is_some_and(|p| p.value.trim() == "CANCELLED"),
            color: Some(text("COLOR")).filter(|color| !color.is_empty()),
            alerts: None,
            other: Vec::new(),
        };
        // Some programs write whole days that end on their only day.
        if event.all_day() && event.length().is_zero() {
            event.end = start.at(start.clock() + Duration::days(1));
        }
        event.check()?;
        let alarms = component.components.iter().filter(|c| c.name == "VALARM");
        let alerts: Vec<Alert> = alarms
            .filter_map(|one| event.read_alert(one, zone))
            .collect();
        event.alerts = Some(alerts);
        event.other = component
            .properties
            .iter()
            .filter(|p| !OWN.contains(&p.name.as_str()))
            .cloned()
            .collect();
        if let Some(status) = component.get("STATUS").filter(|_| !event.cancelled) {
            event.other.push(status.clone());
        }
        Ok(event)
    }

    fn read_alert(&self, alarm: &Component, zone: Tz) -> Option<Alert> {
        let trigger = alarm.get("TRIGGER")?;
        let mut before = if let Ok(before) = minutes_before(&trigger.value) {
            before
        } else {
            let at = Moment::read(trigger, &trigger.value, zone).ok()?;
            (self.start.instant(zone) - at.instant(zone)).num_minutes()
        };
        if trigger.parameter("RELATED") == Some("END") {
            before -= self.length().num_minutes();
        }
        let action = alarm.get("ACTION")?.value.to_uppercase();
        let by = if action.trim() == "EMAIL" {
            By::Email
        } else {
            By::Notification
        };
        Some(Alert { by, before })
    }

    /// The event as a file describes it.
    #[must_use]
    pub fn component(&self) -> Component {
        let mut event = Component::new("VEVENT");
        let lines = &mut event.properties;
        lines.push(Property::text("UID", &self.uid));
        let stamp = Moment::Time(self.stamp.naive_utc(), Tz::UTC);
        lines.push(stamp.property("DTSTAMP"));
        lines.push(self.start.property("DTSTART"));
        // An end that says nothing new is left out, as Proton does.
        let usual = if self.all_day() {
            Duration::days(1)
        } else {
            Duration::zero()
        };
        if self.length() != usual {
            lines.push(self.end.property("DTEND"));
        }
        lines.extend(self.replaces.map(|start| start.property("RECURRENCE-ID")));
        lines.extend(self.repeat.as_ref().map(Repeat::property));
        lines.extend(self.except.iter().map(|start| start.property("EXDATE")));
        if let Some(sequence) = self.sequence {
            lines.push(Property::new("SEQUENCE", sequence.to_string()));
        }
        for (name, text) in [
            ("SUMMARY", &self.title),
            ("LOCATION", &self.place),
            ("DESCRIPTION", &self.note),
        ] {
            if !text.is_empty() {
                lines.push(Property::text(name, text));
            }
        }
        if let Some(organizer) = &self.organizer {
            lines.push(described("ORGANIZER", organizer));
        }
        lines.extend(self.people.iter().map(|one| {
            let role = if one.optional {
                "OPT-PARTICIPANT"
            } else {
                "REQ-PARTICIPANT"
            };
            described("ATTENDEE", one)
                .with("ROLE", role)
                .with("PARTSTAT", one.answer.partstat())
        }));
        if self.cancelled {
            lines.push(Property::new("STATUS", "CANCELLED"));
        }
        lines.extend(
            self.color
                .as_ref()
                .map(|color| Property::text("COLOR", color)),
        );
        lines.extend(self.other.iter().cloned());
        for alert in self.alerts.iter().flatten() {
            let mut alarm = Component::new("VALARM");
            alarm.properties = vec![
                Property::new(
                    "ACTION",
                    match alert.by {
                        By::Notification => "DISPLAY",
                        By::Email => "EMAIL",
                    },
                ),
                Property::new("TRIGGER", alert.trigger()),
                Property::text("DESCRIPTION", &self.title),
            ];
            event.components.push(alarm);
        }
        event
    }
}

fn described(name: &str, person: &Person) -> Property {
    let shown = person.name.as_deref().unwrap_or(&person.email);
    let property = Property::new(name, format!("mailto:{}", person.email)).with("CN", shown);
    match &person.token {
        Some(token) => property.with("X-PM-TOKEN", token),
        None => property,
    }
}

fn person(property: &Property) -> Person {
    let value = property.value.trim();
    let mail = value
        .get(..7)
        .filter(|start| start.eq_ignore_ascii_case("mailto:"))
        .map(|_| &value[7..]);
    let named = property.parameter("EMAIL").or(property.parameter("CN"));
    let email = mail.or(named).unwrap_or(value).to_owned();
    Person {
        name: property
            .parameter("CN")
            .filter(|name| !name.is_empty() && *name != email)
            .map(str::to_owned),
        optional: property.parameter("ROLE") == Some("OPT-PARTICIPANT"),
        answer: match property.parameter("PARTSTAT") {
            Some("ACCEPTED") => Answer::Yes,
            Some("TENTATIVE") => Answer::Maybe,
            Some("DECLINED") => Answer::No,
            _ => Answer::None,
        },
        token: property.parameter("X-PM-TOKEN").map(str::to_owned),
        email,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &str) -> Result<Event, DataError> {
        let text = format!("BEGIN:VEVENT\r\n{lines}\r\nEND:VEVENT");
        Event::read(&Component::parse(&text).expect("works"), Tz::Europe__Oslo)
    }

    #[test]
    fn events_are_written_as_they_are_read() {
        let text = "UID:a@example.com\r\nDTSTAMP:20270101T000000Z\r\n\
            DTSTART;TZID=Europe/Oslo:20270114T180000\r\nDTEND;TZID=Europe/Oslo:20270114T200000\r\n\
            RRULE:FREQ=WEEKLY\r\nEXDATE;TZID=Europe/Oslo:20270121T180000\r\nSEQUENCE:2\r\n\
            SUMMARY:Dinner\\, late\r\nLOCATION:Here\r\nDESCRIPTION:One\\nTwo\r\n\
            ORGANIZER;CN=Kari:mailto:kari@example.com\r\n\
            ATTENDEE;CN=ola@example.com;ROLE=OPT-PARTICIPANT;PARTSTAT=TENTATIVE:mailto:ola@example.com\r\n\
            TRANSP:OPAQUE\r\nX-PM-CONFERENCE-ID:abc\r\n\
            BEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-PT15M\r\nDESCRIPTION:Dinner\\, late\r\nEND:VALARM";
        let event = read(text).expect("works");
        assert_eq!(event.title, "Dinner, late");
        assert_eq!(event.note, "One\nTwo");
        assert_eq!(event.people[0].answer, Answer::Maybe);
        assert!(event.people[0].optional && event.has_people());
        assert_eq!(event.length(), Duration::hours(2));
        let again = Event::read(&event.component(), Tz::UTC).expect("works");
        assert_eq!(again, event);
        for line in ["TRANSP:OPAQUE", "X-PM-CONFERENCE-ID:abc", "SEQUENCE:2"] {
            assert!(event.component().to_string().contains(line), "{line}");
        }
    }

    #[test]
    fn a_missing_end_is_filled_in() {
        let day = read("UID:a\r\nDTSTART;VALUE=DATE:20270114").expect("works");
        assert_eq!(day.length(), Duration::days(1));
        assert!(day.component().get("DTEND").is_none());
        let long = read("UID:a\r\nDTSTART:20270114T180000Z\r\nDURATION:PT1H30M").expect("works");
        assert_eq!(long.length(), Duration::minutes(90));
        let point = read("UID:a\r\nDTSTART:20270114T180000Z").expect("works");
        assert!(point.length().is_zero());
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for (lines, error) in [
            ("DTSTART:20270114T180000Z", DataError::Missing("UID")),
            ("UID:a", DataError::Missing("start")),
            (
                "UID:a\r\nDTSTART:20270114T180000Z\r\nDTEND:20270114T170000Z",
                DataError::EndsFirst,
            ),
            (
                "UID:a\r\nDTSTART;VALUE=DATE:20270114\r\nDTEND:20270114T170000Z",
                DataError::EndsFirst,
            ),
            (
                "UID:a\r\nDTSTART;TZID=Mars:20270114T180000",
                DataError::bad("time zone", "Mars"),
            ),
        ] {
            assert_eq!(read(lines), Err(error), "{lines}");
        }
    }

    #[test]
    fn a_call_is_found_only_at_known_places() {
        let mut event = read("UID:a\r\nDTSTART:20270114T180000Z").expect("works");
        event.note = "Join: https://example.zoom.us/j/1?pwd=2\nBye".to_owned();
        assert_eq!(
            event.call().expect("works"),
            "https://example.zoom.us/j/1?pwd=2"
        );
        for sly in [
            "https://zoom.us.example.org/j/1",
            "https://zoom.us@example.org/",
            "https://notzoom.us/",
            "javascript:zoom.us",
        ] {
            event.note = sly.to_owned();
            assert_eq!(event.call(), None, "{sly}");
        }
    }
}
