//! Accounts, calendars and events for the unit tests.

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Profile, Service, Way};
use calendar_data::{Event, Moment, Tz};
use chrono::{NaiveDate, NaiveDateTime};

use crate::{Calendar, CalendarId, Entry, EventId, Kind, Shown};

pub(crate) fn day(text: &str) -> NaiveDate {
    text.parse().expect("a day")
}

/// A time in Oslo.
pub(crate) fn time(text: &str) -> Moment {
    let clock = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time");
    Moment::Time(clock, Tz::Europe__Oslo)
}

/// An account with this name, and an ID made of it.
pub(crate) fn account(name: &str) -> AccountInfo {
    AccountInfo {
        id: AccountId(format!("id-{name}")),
        service: Service::Proton,
        name: name.to_owned(),
        email: format!("{name}@example.org"),
        profile: Profile::default(),
        signed_in_at: 0,
        state: State::Active,
        waiting_until: None,
        in_combined: true,
        ways: Way::ALL.to_vec(),
        apps: Vec::new(),
        default_for: Vec::new(),
        notify: true,
    }
}

pub(crate) fn calendar(name: &str) -> Calendar {
    Calendar {
        id: CalendarId(format!("cal-{name}==")),
        name: name.to_owned(),
        about: String::new(),
        color: "#8080FF".to_owned(),
        shown: true,
        kind: Kind::Own,
        owner: None,
        address: "one@example.org".to_owned(),
        writable: true,
        usable: true,
        is_default: false,
    }
}

/// An event with this title, and IDs made of it.
pub(crate) fn shown(title: &str, start: Moment, end: Moment) -> Shown {
    let calendar = calendar("Personal");
    let mut event = Event::new(format!("{title}@example.org"), start, end);
    event.title = title.to_owned();
    Shown {
        account: account("one"),
        entry: Entry {
            calendar: calendar.id.clone(),
            id: EventId(format!("event-{title}==")),
            event,
            unreadable: None,
            doubt: None,
        },
        calendar,
    }
}
