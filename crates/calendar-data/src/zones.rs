//! Time zones by name, and as calendar files describe them.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc};
use chrono_tz::{OffsetComponents, OffsetName, Tz};

use crate::text::{Component, Property};

/// What Microsoft's programs call the zones, for the files they write. From
/// Unicode's `windowsZones.xml`, the main zone of each.
const MICROSOFT: &[(&str, &str)] = &[
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Argentina Standard Time", "America/Argentina/Buenos_Aires"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("Central Standard Time", "America/Chicago"),
    ("China Standard Time", "Asia/Shanghai"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Eastern Standard Time", "America/New_York"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("FLE Standard Time", "Europe/Kyiv"),
    ("GMT Standard Time", "Europe/London"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("India Standard Time", "Asia/Kolkata"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Mountain Standard Time", "America/Denver"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("UTC", "UTC"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("W. Europe Standard Time", "Europe/Berlin"),
];

/// The last year a zone is described for. Proton takes no later dates either.
const LAST_YEAR: i32 = 2037;

/// The zone with this name, also as Microsoft's programs write it.
#[must_use]
pub fn zone(name: &str) -> Option<Tz> {
    let name = name.trim();
    if let Ok(zone) = name.parse() {
        return Some(zone);
    }
    let known = MICROSOFT.iter().find(|(theirs, _)| *theirs == name);
    if let Some((_, ours)) = known {
        return ours.parse().ok();
    }
    // Some programs put their own name in front: `/example.org/Europe/Oslo`.
    let mut parts = name.rsplitn(3, '/');
    let (city, area) = (parts.next()?, parts.next()?);
    format!("{area}/{city}").parse().ok()
}

/// How a time was changed at a point: what files call an observance.
fn observance(zone: Tz, before: DateTime<Utc>, at: DateTime<Utc>) -> Component {
    let offset = |time: DateTime<Utc>| {
        let seconds = zone
            .offset_from_utc_datetime(&time.naive_utc())
            .fix()
            .local_minus_utc();
        let (sign, seconds) = if seconds < 0 {
            ('-', -seconds)
        } else {
            ('+', seconds)
        };
        format!("{sign}{:02}{:02}", seconds / 3600, seconds % 3600 / 60)
    };
    let now = zone.offset_from_utc_datetime(&at.naive_utc());
    let summer = now.dst_offset() != Duration::zero();
    let mut part = Component::new(if summer { "DAYLIGHT" } else { "STANDARD" });
    // It starts at the time the clock showed before.
    let shown: NaiveDateTime = before.with_timezone(&zone).naive_local() + (at - before);
    part.properties = vec![
        Property::new("DTSTART", shown.format("%Y%m%dT%H%M%S").to_string()),
        Property::new("TZOFFSETFROM", offset(before)),
        Property::new("TZOFFSETTO", offset(at)),
    ];
    if let Some(name) = now.abbreviation() {
        part.properties.push(Property::text("TZNAME", name));
    }
    part
}

/// A zone as calendar files describe it, from this year on.
pub(crate) fn described(zone: Tz, from_year: i32) -> Component {
    let mut whole = Component::new("VTIMEZONE");
    whole.properties.push(Property::new("TZID", zone.name()));
    let offset = |time: DateTime<Utc>| zone.offset_from_utc_datetime(&time.naive_utc()).fix();
    let start = |year| {
        let day = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(NaiveDate::MIN);
        day.and_time(chrono::NaiveTime::MIN).and_utc()
    };
    let first = start(from_year.clamp(1970, LAST_YEAR));
    whole.components.push(observance(zone, first, first));
    let mut day = first;
    while day.year() <= LAST_YEAR {
        let next = day + Duration::days(1);
        if offset(day) != offset(next) {
            // Halve the day until the minute of the change is found.
            let (mut before, mut after) = (day, next);
            while after - before > Duration::minutes(1) {
                let middle = before + Duration::minutes((after - before).num_minutes() / 2);
                if offset(middle) == offset(before) {
                    before = middle;
                } else {
                    after = middle;
                }
            }
            whole.components.push(observance(zone, before, after));
        }
        day = next;
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_are_known_by_all_their_names() {
        assert_eq!(zone("Europe/Oslo"), Some(Tz::Europe__Oslo));
        assert_eq!(zone("W. Europe Standard Time"), Some(Tz::Europe__Berlin));
        assert_eq!(zone("/example.org/Europe/Oslo"), Some(Tz::Europe__Oslo));
        assert_eq!(zone("My zone"), None);
        for (theirs, _) in MICROSOFT {
            assert!(zone(theirs).is_some(), "{theirs}");
        }
    }

    #[test]
    fn a_zone_is_described_with_its_changes() {
        let text = described(Tz::Europe__Oslo, 2027).to_string();
        // 28 March 2027, when 02:00 becomes 03:00.
        let summer = "BEGIN:DAYLIGHT\r\nDTSTART:20270328T020000\r\nTZOFFSETFROM:+0100\r\n\
                      TZOFFSETTO:+0200\r\nTZNAME:CEST";
        assert!(text.contains(summer), "{text}");
        let winter = "BEGIN:STANDARD\r\nDTSTART:20271031T030000\r\nTZOFFSETFROM:+0200\r\n\
                      TZOFFSETTO:+0100\r\nTZNAME:CET";
        assert!(text.contains(winter), "{text}");
        assert_eq!(described(Tz::UTC, 2027).components.len(), 1);
    }
}
