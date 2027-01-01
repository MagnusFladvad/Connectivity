//! Whole calendar files.

use chrono::Datelike;
use chrono_tz::Tz;

use crate::text::{Component, Property, unescaped};
use crate::{DataError, Event, Moment, zones};

/// What a calendar file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarFile {
    /// The calendar's name, if the file has one.
    pub name: Option<String>,
    /// Its events.
    pub events: Vec<Event>,
    /// The events that can't be used.
    pub skipped: Vec<Skipped>,
}

/// An event that can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// Its title.
    pub title: String,
    /// Why.
    pub reason: DataError,
}

/// Reads a calendar file. A time without a zone is in the zone the file names,
/// or else in `zone`.
pub fn read_file(text: &str, zone: Tz) -> Result<CalendarFile, DataError> {
    let whole = Component::parse(text)?;
    if whole.name != "VCALENDAR" {
        return Err(DataError::NotACalendar);
    }
    let words = |name| whole.get(name).map(|p| unescaped(&p.value));
    let zone = words("X-WR-TIMEZONE")
        .and_then(|name| zones::zone(&name))
        .unwrap_or(zone);
    let mut file = CalendarFile {
        name: words("X-WR-CALNAME").filter(|name| !name.trim().is_empty()),
        ..CalendarFile::default()
    };
    for one in whole.components.iter().filter(|c| c.name == "VEVENT") {
        match Event::read(one, zone) {
            Ok(event) => file.events.push(event),
            Err(reason) => file.skipped.push(Skipped {
                title: one
                    .get("SUMMARY")
                    .map_or_else(String::new, |p| unescaped(&p.value)),
                reason,
            }),
        }
    }
    Ok(file)
}

/// Writes a calendar file.
#[must_use]
pub fn write_file(name: &str, about: &str, zone: Tz, events: &[Event]) -> String {
    let mut more = vec![
        Property::text("X-WR-CALNAME", name),
        Property::new("X-WR-TIMEZONE", zone.name()),
    ];
    if !about.is_empty() {
        more.push(Property::text("X-WR-CALDESC", about));
    }
    let written = events.iter().map(Event::component).collect();
    let events: Vec<&Event> = events.iter().collect();
    whole("PUBLISH", &more, &events, written)
}

/// A file with these events, as they were `written`, and the time zones that
/// they use.
pub(crate) fn whole(
    method: &str,
    more: &[Property],
    events: &[&Event],
    written: Vec<Component>,
) -> String {
    let mut whole = Component::new("VCALENDAR");
    whole.properties = vec![
        Property::new("VERSION", "2.0"),
        Property::new("PRODID", "-//Connectivity//Calendar//EN"),
        Property::new("CALSCALE", "GREGORIAN"),
        Property::new("METHOD", method),
    ];
    whole.properties.extend_from_slice(more);
    let mut used: Vec<(Tz, i32)> = Vec::new();
    for moment in events.iter().flat_map(|event| [event.start, event.end]) {
        let Moment::Time(time, zone) = moment else {
            continue;
        };
        match used.iter_mut().find(|(known, _)| *known == zone) {
            _ if zone == Tz::UTC => {}
            Some((_, year)) => *year = time.year().min(*year),
            None => used.push((zone, time.year())),
        }
    }
    let zones = used
        .into_iter()
        .map(|(zone, year)| zones::described(zone, year));
    whole.components = zones.chain(written).collect();
    format!("{whole}\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "BEGIN:VCALENDAR\nVERSION:2.0\nX-WR-CALNAME:Club\\, north\n\
        X-WR-TIMEZONE:America/New_York\nBEGIN:VEVENT\nUID:1\nDTSTAMP:20270101T000000Z\n\
        DTSTART:20270114T180000\nDTEND:20270114T190000\nSUMMARY:Without a zone\nEND:VEVENT\n\
        BEGIN:VEVENT\nUID:2\nSUMMARY:Without a start\nEND:VEVENT\n\
        BEGIN:VTODO\nUID:3\nEND:VTODO\nEND:VCALENDAR\n";

    #[test]
    fn a_file_gives_what_it_can() {
        let file = read_file(FILE, Tz::Europe__Oslo).expect("works");
        assert_eq!(file.name.as_deref(), Some("Club, north"));
        assert_eq!(file.events.len(), 1);
        assert_eq!(file.events[0].start.zone(), Some(Tz::America__New_York));
        assert_eq!(file.skipped.len(), 1);
        assert_eq!(file.skipped[0].title, "Without a start");
        assert!(read_file("BEGIN:VCARD\nEND:VCARD", Tz::UTC).is_err());
    }

    #[test]
    fn a_written_file_can_be_read() {
        let events = read_file(FILE, Tz::UTC).expect("works").events;
        let text = write_file("Club", "Ours", Tz::Europe__Oslo, &events);
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 1);
        let file = read_file(&text, Tz::UTC).expect("works");
        assert_eq!(file.events, events);
        assert_eq!(file.name.as_deref(), Some("Club"));
    }
}
