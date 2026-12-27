//! The signed and encrypted parts of an event.
//!
//! Proton can read when an event is, and that it repeats, to find events and
//! send alerts. What it is about is encrypted. Proton's web app splits an
//! event in `packages/calendar/veventHelper.ts` (`getVeventParts`); the lists
//! of properties are in `packages/shared/lib/calendar/constants.ts`.

use calendar_data::{Alert, Answer, By, Component, Event, Moment, Property, Tz};
use chrono::DateTime;
use proton_api::{
    AddedAttendee, AttendeeAnswer, CalendarEvent, EventAlert, EventContent, EventPart, NewEventPart,
};
use proton_crypto::{
    CryptoError, PrivateKey, PublicKey, SessionKey, Verification, decrypt_part, encrypt_part,
    generate_event_key, key_for_reader, open_event_key, sign_part, verify_part,
};

use crate::people::{News, status};
use crate::{CalendarError, Role};

/// In every part.
const EVERYWHERE: &[&str] = &["UID", "DTSTAMP"];
/// What Proton may read.
const SHARED_SIGNED: &[&str] = &[
    "DTSTART",
    "DTEND",
    "RECURRENCE-ID",
    "RRULE",
    "EXDATE",
    "ORGANIZER",
    "SEQUENCE",
    "X-PM-CONFERENCE-ID",
];
/// The same, about this calendar's copy.
const CALENDAR_SIGNED: &[&str] = &["EXDATE", "STATUS", "TRANSP"];
/// What Proton may not read, about this calendar's copy.
const CALENDAR_ENCRYPTED: &[&str] = &["COMMENT"];

/// An event that was read.
#[derive(Clone, Debug)]
pub(crate) struct Read {
    pub event: Event,
    /// Why some of it can't be read.
    pub unreadable: Option<String>,
    /// Why it may not be from whom it says.
    pub doubt: Option<String>,
    /// Who the user is in it.
    pub role: Role,
}

/// The session keys of an event's encrypted parts.
#[derive(Clone, Debug)]
pub(crate) struct EventKeys {
    pub shared: SessionKey,
    pub calendar: Option<SessionKey>,
}

/// Opens an event's session keys. `address_keys` are for invitations.
pub(crate) fn event_keys(
    raw: &CalendarEvent,
    calendar_keys: &[PrivateKey],
    address_keys: &[PrivateKey],
) -> Result<EventKeys, CryptoError> {
    let shared = match (&raw.address_key_packet, &raw.shared_key_packet) {
        (Some(packet), _) if !address_keys.is_empty() => open_event_key(packet, address_keys)?,
        (_, packet) => open_event_key(packet.as_deref().unwrap_or_default(), calendar_keys)?,
    };
    let calendar = raw.calendar_key_packet.as_deref();
    Ok(EventKeys {
        shared,
        calendar: calendar
            .map(|packet| open_event_key(packet, calendar_keys))
            .transpose()?,
    })
}

/// Reads an event. Parts that can't be read are left out, and noted.
pub(crate) fn read(
    raw: &CalendarEvent,
    keys: &Result<EventKeys, CryptoError>,
    signers: impl Fn(&str) -> Option<Vec<PublicKey>>,
) -> Read {
    let mut unreadable = None;
    let mut doubt = None;
    let mut whole = Component::new("VEVENT");
    let shared = raw.shared_events.iter().map(|part| (part, false));
    let calendar = raw.calendar_events.iter().map(|part| (part, true));
    let attendees = raw.attendees_events.iter().map(|part| (part, false));
    let mut parts: Vec<_> = shared.chain(calendar).chain(attendees).collect();
    // What Proton can read says when the event is, even if nothing else opens.
    parts.sort_by_key(|(part, own)| (*own, part.is_encrypted()));
    for (part, own) in parts {
        let read = match keys {
            _ if !part.is_encrypted() => Ok(None),
            Ok(EventKeys {
                calendar: Some(key),
                ..
            }) if own => Ok(Some(key)),
            Ok(keys) => Ok(Some(&keys.shared)),
            Err(error) => Err(error.to_string()),
        };
        let read = read.and_then(|key| read_part(part, key, &signers));
        match read {
            Ok((component, checked)) => {
                if let Verification::Invalid(reason) = checked {
                    doubt.get_or_insert(reason);
                }
                add(&mut whole, component);
            }
            Err(reason) => {
                unreadable.get_or_insert(reason);
            }
        }
    }
    let mut event = match Event::read(&whole, Tz::UTC) {
        Ok(event) => event,
        Err(error) => {
            unreadable.get_or_insert(error.to_string());
            outline(raw)
        }
    };
    for person in &mut event.people {
        let answers = &raw.attendees_info.attendees;
        let known = answers
            .iter()
            .find(|answer| Some(&answer.token) == person.token.as_ref());
        person.answer = match known.map(|answer| answer.status) {
            Some(1) => Answer::Maybe,
            Some(2) => Answer::No,
            Some(3) => Answer::Yes,
            _ => Answer::None,
        };
    }
    event.color.clone_from(&raw.color);
    let alerts = raw.notifications.as_ref();
    event.alerts = alerts.map(|alerts| read_alerts(alerts));
    Read {
        event,
        unreadable,
        doubt,
        role: Role::default(),
    }
}

fn read_part(
    part: &EventPart,
    key: Option<&SessionKey>,
    signers: &impl Fn(&str) -> Option<Vec<PublicKey>>,
) -> Result<(Component, Verification), String> {
    let signature = part.signature.as_deref();
    let signers = signers(&part.author);
    let known = signers.as_deref().unwrap_or_default();
    let (text, checked) = match key {
        Some(key) => {
            let read = decrypt_part(&part.data, signature, key, known);
            let read = read.map_err(|error| error.to_string())?;
            (read.value, read.verification)
        }
        None => (part.data.clone(), verify_part(&part.data, signature, known)),
    };
    let checked = match (checked, signers) {
        // Calendars that Proton keeps, and links, aren't signed.
        (_, _) if !part.is_signed() => Verification::NotSigned,
        // Someone whose keys Proton doesn't give can't be checked.
        (_, None) => Verification::NotSigned,
        (Verification::NotSigned, _) => Verification::Invalid("it isn't signed".to_owned()),
        (checked, _) => checked,
    };
    let component = Component::parse(&text).map_err(|error| error.to_string())?;
    let event = if component.name == "VEVENT" {
        Some(component)
    } else {
        let mut inside = component.components.into_iter();
        inside.find(|inside| inside.name == "VEVENT")
    };
    let event = event.ok_or("it holds no event")?;
    Ok((event, checked))
}

/// Adds what a part says about things that no earlier part did.
fn add(whole: &mut Component, part: Component) {
    let new: Vec<Property> = part
        .properties
        .into_iter()
        .filter(|property| whole.get(&property.name).is_none())
        .collect();
    whole.properties.extend(new);
}

/// What Proton says about an event that can't be read.
fn outline(raw: &CalendarEvent) -> Event {
    let moment = |time: i64| {
        let time = DateTime::from_timestamp(time, 0).unwrap_or_default();
        if raw.full_day == 1 {
            return Moment::Day(time.date_naive());
        }
        let zone = raw.start_timezone.parse().unwrap_or(Tz::UTC);
        Moment::Time(time.with_timezone(&zone).naive_local(), zone)
    };
    let start = moment(raw.start_time);
    let end = moment(raw.end_time.max(raw.start_time));
    Event::new(raw.uid.clone(), start, end)
}

/// Reads alerts, the nearest to the start first. Proton gives them in an
/// order of its own.
pub(crate) fn read_alerts(raw: &[EventAlert]) -> Vec<Alert> {
    let mut alerts: Vec<Alert> = raw.iter().filter_map(read_alert).collect();
    alerts.sort_by_key(|alert| (alert.before, alert.by == By::Email));
    alerts
}

/// An alert as Proton says it.
fn read_alert(alert: &EventAlert) -> Option<Alert> {
    let read: Alert = alert.trigger.parse().ok()?;
    Some(Alert {
        by: if alert.kind == 0 {
            By::Email
        } else {
            By::Notification
        },
        ..read
    })
}

/// An alert as Proton takes it: in one unit for an event with a time.
pub(crate) fn write_alert(alert: Alert, all_day: bool) -> EventAlert {
    EventAlert {
        kind: match alert.by {
            By::Email => 0,
            By::Notification => 1,
        },
        trigger: if all_day {
            alert.trigger()
        } else {
            alert.trigger_in_one_unit()
        },
    }
}

/// Which parts an event consists of.
struct Split {
    shared_signed: String,
    shared_encrypted: String,
    calendar_signed: Option<String>,
    calendar_encrypted: Option<String>,
    attendees: Option<String>,
}

fn split(event: &Event) -> Split {
    // Its color and alerts go beside the parts.
    let mut plain = event.clone();
    plain.color = None;
    plain.alerts = None;
    let whole = plain.component();
    let pick = |wanted: &dyn Fn(&str) -> bool| {
        let mut part = Component::new("VEVENT");
        part.properties = whole
            .properties
            .iter()
            .filter(|p| p.name != ATTENDEE)
            .filter(|p| EVERYWHERE.contains(&p.name.as_str()) || wanted(&p.name))
            .cloned()
            .collect();
        part
    };
    let more = |part: Component| (part.properties.len() > EVERYWHERE.len()).then(|| wrap(part));
    // People have a part of their own. What they answered is beside it.
    let people = whole.properties.iter().filter(|p| p.name == ATTENDEE);
    let mut attendees = Component::new("VEVENT");
    attendees.properties = vec![Property::text("UID", &event.uid)];
    attendees.properties.extend(people.cloned().map(|mut line| {
        line.parameters.retain(|(name, _)| name != "PARTSTAT");
        line.with("RSVP", "TRUE")
    }));
    Split {
        attendees: (!event.people.is_empty()).then(|| wrap(attendees)),
        shared_signed: wrap(pick(&|name| SHARED_SIGNED.contains(&name))),
        shared_encrypted: wrap(pick(&|name| {
            ![SHARED_SIGNED, CALENDAR_SIGNED, CALENDAR_ENCRYPTED]
                .iter()
                .any(|taken| taken.contains(&name))
        })),
        calendar_signed: more(pick(&|name| CALENDAR_SIGNED.contains(&name))),
        calendar_encrypted: more(pick(&|name| CALENDAR_ENCRYPTED.contains(&name))),
    }
}

fn wrap(event: Component) -> String {
    let mut calendar = Component::new("VCALENDAR");
    calendar.properties = vec![
        Property::new("VERSION", "2.0"),
        Property::new("PRODID", "-//Connectivity//Calendar//EN"),
    ];
    calendar.components.push(event);
    calendar.to_string()
}

const ATTENDEE: &str = "ATTENDEE";
const SIGNED: u8 = 2;
const ENCRYPTED: u8 = 3;

fn signed(text: String, signer: &PrivateKey) -> Result<NewEventPart, CryptoError> {
    Ok(NewEventPart {
        kind: SIGNED,
        signature: sign_part(&text, signer)?,
        data: text,
    })
}

/// What Proton tells the calendars of people about one cancelled repeat.
pub(crate) fn cancelled(
    repeat: &Event,
    signer: &PrivateKey,
) -> Result<Vec<NewEventPart>, CryptoError> {
    Ok(vec![signed(split(repeat).shared_signed, signer)?])
}

/// Someone else's event, for another calendar of the user: everything but what
/// only who invites may write.
pub(crate) fn write_own(
    event: &Event,
    keys: &EventKeys,
    calendar_key: &PrivateKey,
    signer: &PrivateKey,
) -> Result<EventContent, CalendarError> {
    let mut content = write(event, Some(keys), calendar_key, true, signer, None)?;
    content.shared_event_content = None;
    content.attendees_event_content.clear();
    content.attendees = None;
    content.is_organizer = Some(0);
    Ok(content)
}

/// Encrypts and signs an event. `keys` are those of the event if it is there
/// already, and `news` says who joins and who leaves; `target` is the key of the calendar it goes to, if that's new.
pub(crate) fn write(
    event: &Event,
    keys: Option<&EventKeys>,
    calendar_key: &PrivateKey,
    is_new_there: bool,
    signer: &PrivateKey,
    news: Option<&News>,
) -> Result<EventContent, CalendarError> {
    let parts = split(event);
    let mut content = EventContent {
        permissions: 1,
        notifications: event.alerts.as_ref().map(|alerts| {
            let alerts = alerts.iter();
            alerts
                .map(|alert| write_alert(*alert, event.all_day()))
                .collect()
        }),
        color: event.color.clone(),
        ..EventContent::default()
    };
    let sealed = |known: Option<&SessionKey>| match known {
        Some(key) if is_new_there => {
            let packet = proton_crypto::seal_event_key(key, calendar_key)?;
            Ok((key.clone(), Some(packet)))
        }
        Some(key) => Ok((key.clone(), None)),
        None => generate_event_key(calendar_key).map(|(key, packet)| (key, Some(packet))),
    };
    let encrypted = |text: &str, key: &SessionKey| {
        let part = encrypt_part(text, key, signer)?;
        Ok::<_, CryptoError>(NewEventPart {
            kind: ENCRYPTED,
            data: part.data,
            signature: part.armored_signature,
        })
    };
    let (key, packet) = sealed(keys.map(|keys| &keys.shared))?;
    content.shared_key_packet = packet;
    content.shared_event_content = Some(vec![
        signed(parts.shared_signed, signer)?,
        encrypted(&parts.shared_encrypted, &key)?,
    ]);
    if let Some(text) = parts.attendees {
        content.attendees_event_content = vec![encrypted(&text, &key)?];
    }
    let people = event.people.iter().map(|person| AttendeeAnswer {
        token: person.token.clone().unwrap_or_default(),
        status: status(person.answer),
        comment: (),
    });
    content.attendees = Some(people.collect());
    if let Some(news) = news {
        content.removed_attendee_addresses = news.removed();
        for (email, theirs) in &news.keys {
            content.added_proton_attendees.push(AddedAttendee {
                email: email.clone(),
                address_key_packet: key_for_reader(&key, theirs)?,
            });
        }
    }
    if let Some(text) = parts.calendar_signed {
        content.calendar_event_content.push(signed(text, signer)?);
    }
    if let Some(text) = parts.calendar_encrypted {
        let (key, packet) = sealed(keys.and_then(|keys| keys.calendar.as_ref()))?;
        content.calendar_key_packet = packet;
        content.calendar_event_content.push(encrypted(&text, &key)?);
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use calendar_data::Person;
    use chrono::NaiveDate;
    use proton_crypto::AsPublicKeyRef;
    use proton_rpgp::{DEFAULT_PROFILE, KeyGenerator};

    use super::*;

    fn event() -> Event {
        let day = NaiveDate::from_ymd_opt(2027, 1, 14).expect("a day");
        let at = |hour| {
            let time = day.and_hms_opt(hour, 0, 0).expect("a time");
            Moment::Time(time, Tz::Europe__Oslo)
        };
        let mut event = Event::new("a@proton.me".to_owned(), at(18), at(20));
        event.title = "Dinner".to_owned();
        event.place = "The place".to_owned();
        event.note = "Bring cake".to_owned();
        event.repeat = Some("FREQ=WEEKLY".parse().expect("a rule"));
        event.color = Some("#EC3E7C".to_owned());
        event.alerts = Some(vec![Alert::notification(90)]);
        event.organizer = Some(Person::new("someone@example.com"));
        event.people = ["one@example.org", "two@example.org"]
            .map(Person::new)
            .to_vec();
        for (person, answer) in event.people.iter_mut().zip([Answer::Yes, Answer::None]) {
            person.token = Some(format!("token of {}", person.email.len()) + answer.partstat());
            person.answer = answer;
        }
        event.other = vec![
            Property::new("TRANSP", "TRANSPARENT"),
            Property::text("COMMENT", "Secret comment"),
            Property::text("X-UNKNOWN", "Secret too"),
        ];
        event
    }

    fn key() -> PrivateKey {
        KeyGenerator::new(DEFAULT_PROFILE.clone())
            .with_user_id("someone", "someone@example.com")
            .generate()
            .expect("generates")
    }

    #[test]
    fn alerts_come_with_the_nearest_first() {
        // The order in which Proton gave them back.
        let given = [(0, 1440), (1, 90), (1, 15)].map(|(by, before)| {
            let by = if by == 0 { By::Email } else { By::Notification };
            write_alert(Alert { by, before }, false)
        });
        let read: Vec<i64> = read_alerts(&given).iter().map(|one| one.before).collect();
        assert_eq!(read, [15, 90, 1440]);
    }

    /// The event as Proton hands it back.
    fn stored(event: &Event, content: EventContent) -> CalendarEvent {
        let parts = |parts: Vec<NewEventPart>| {
            let parts = parts.into_iter().map(|part| EventPart {
                kind: part.kind,
                data: part.data,
                signature: Some(part.signature),
                author: "someone@example.com".to_owned(),
            });
            parts.collect()
        };
        CalendarEvent {
            id: proton_api::CalendarEventId::new("e"),
            shared_event_id: "s".to_owned(),
            calendar_id: proton_api::CalendarId::new("c"),
            uid: event.uid.clone(),
            start_time: event.start.instant(Tz::UTC).timestamp(),
            end_time: event.end.instant(Tz::UTC).timestamp(),
            start_timezone: "Europe/Oslo".to_owned(),
            full_day: 0,
            modify_time: 0,
            recurrence_id: None,
            color: content.color,
            is_organizer: 1,
            shared_key_packet: content.shared_key_packet,
            address_key_packet: None,
            address_id: None,
            calendar_key_packet: content.calendar_key_packet,
            is_proton_proton_invite: false,
            is_personal_single_edit: false,
            shared_events: parts(content.shared_event_content.unwrap_or_default()),
            calendar_events: parts(content.calendar_event_content),
            attendees_events: parts(content.attendees_event_content),
            attendees_info: proton_api::AttendeesInfo {
                attendees: content
                    .attendees
                    .into_iter()
                    .flatten()
                    .map(|one| proton_api::EventAttendee {
                        id: "x".to_owned(),
                        token: one.token,
                        status: one.status,
                    })
                    .collect(),
                more_attendees: 0,
            },
            notifications: content.notifications,
        }
    }

    #[test]
    fn an_event_is_read_as_it_was_written() {
        let (calendar, signer) = (key(), key());
        let event = event();
        let content = write(&event, None, &calendar, true, &signer, None).expect("writes");
        let raw = stored(&event, content);
        let own = |_: &str| Some(vec![signer.as_public_key().clone()]);
        let keys = event_keys(&raw, std::slice::from_ref(&calendar), &[]);
        let read = read(&raw, &keys, own);
        assert_eq!((read.unreadable, read.doubt), (None, None));
        let mut again = read.event;
        again.other.sort_by(|a, b| a.name.cmp(&b.name));
        let mut event = event;
        event.other.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(again, event);
    }

    #[test]
    fn proton_can_not_read_what_an_event_is_about() {
        let (calendar, signer) = (key(), key());
        let event = event();
        let content = write(&event, None, &calendar, true, &signer, None).expect("writes");
        let sent = serde_json::to_string(&content).expect("encodes");
        for secret in [
            "Dinner",
            "The place",
            "Bring cake",
            "Secret",
            "one@example.org",
        ] {
            assert!(!sent.contains(secret), "{secret}");
        }
        for plain in ["FREQ=WEEKLY", "TRANSPARENT", "20270114T180000", "-PT90M"] {
            assert!(sent.contains(plain), "{plain}");
        }
    }

    #[test]
    fn a_change_keeps_the_keys_of_the_event() {
        let (calendar, signer) = (key(), key());
        let mut event = event();
        let content = write(&event, None, &calendar, true, &signer, None).expect("writes");
        let raw = stored(&event, content);
        let keys = event_keys(&raw, std::slice::from_ref(&calendar), &[]).expect("opens");
        event.title = "Lunch".to_owned();
        let change = write(&event, Some(&keys), &calendar, false, &signer, None).expect("writes");
        assert!(change.shared_key_packet.is_none() && change.calendar_key_packet.is_none());
        let changed = CalendarEvent {
            shared_key_packet: raw.shared_key_packet,
            calendar_key_packet: raw.calendar_key_packet,
            ..stored(&event, change)
        };
        let keys = event_keys(&changed, &[calendar], &[]);
        assert_eq!(read(&changed, &keys, |_| None).event.title, "Lunch");
    }

    #[test]
    fn an_event_that_can_not_be_read_still_has_its_time() {
        let (calendar, signer) = (key(), key());
        let event = event();
        let content = write(&event, None, &calendar, true, &signer, None).expect("writes");
        let mut raw = stored(&event, content);
        let keys = event_keys(&raw, &[key()], &[]);
        let locked = read(&raw, &keys, |_| None);
        assert!(locked.unreadable.is_some());
        assert_eq!(locked.event.start, event.start);
        assert!(locked.event.title.is_empty());
        assert_eq!(locked.event.repeat, event.repeat);

        raw.shared_events.clear();
        let bare = read(&raw, &keys, |_| None);
        assert_eq!(bare.event.start, event.start);
        assert_eq!(bare.event.end, event.end);
    }

    #[test]
    fn a_forged_event_is_doubted() {
        let (calendar, signer) = (key(), key());
        let event = event();
        let content = write(&event, None, &calendar, true, &signer, None).expect("writes");
        let mut raw = stored(&event, content);
        let keys = event_keys(&raw, std::slice::from_ref(&calendar), &[]);
        let own = |_: &str| Some(vec![signer.as_public_key().clone()]);
        let time = &mut raw.shared_events[0];
        time.data = time.data.replace("T180000", "T190000");
        assert!(read(&raw, &keys, own).doubt.is_some());
        raw.shared_events[0].signature = None;
        assert!(read(&raw, &keys, own).doubt.is_some());
        // Whoever signed can't be asked for: nothing is claimed.
        assert!(read(&raw, &keys, |_| None).doubt.is_none());
    }
}
