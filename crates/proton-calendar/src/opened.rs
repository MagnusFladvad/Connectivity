//! A calendar whose keys are open, and the events read from it.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use calendar_data::{Moment, Occurrence, Tz, occurrences, same};
use chrono::{Duration, NaiveDate};
use proton_api::{
    AddressId, ApiClient, ApiError, CalendarEvent, CalendarEventId, CalendarId, CalendarKind,
    CalendarSettings, EVENTS_PAGE, EventChange, EventsKind, EventsWindow, WINDOW_DAYS,
};
use proton_auth::AccountKeys;
use proton_crypto::{PrivateKey, open_calendar_passphrase, unlock_calendar_key};

use crate::parts::{EventKeys, Read, event_keys, read};
use crate::people::role;
use crate::store::{Found, Signers};
use crate::{CalendarError, parts};

/// More changes than this are read again as whole pages, not one by one.
const MOST_CHANGES: usize = 30;

/// More stretches of days than this, and reading every event takes fewer
/// requests.
const MOST_STRETCHES: usize = 5;

/// An event that was read, and what it was read from.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub raw: CalendarEvent,
    pub read: Read,
}

pub(crate) struct Opened {
    pub id: CalendarId,
    /// Who the user is in this calendar.
    pub member_id: String,
    pub address_id: AddressId,
    pub writable: bool,
    /// The calendar's keys, the one for new events first.
    pub keys: Vec<PrivateKey>,
    pub settings: CalendarSettings,
    /// When the settings were read.
    settings_read: Instant,
    /// Where to ask for changes from.
    cursor: Option<String>,
    /// The days whose events were read, first and last, not overlapping.
    loaded: Vec<(NaiveDate, NaiveDate)>,
    /// Whether every event was read.
    everything: bool,
    pub events: BTreeMap<CalendarEventId, Known>,
}

impl Opened {
    /// Opens a calendar with one call.
    pub async fn open(
        api: &ApiClient,
        account: &AccountKeys,
        calendar: &proton_api::Calendar,
    ) -> Result<Self, CalendarError> {
        let listed = calendar.members.first().ok_or(CalendarError::NoCalendar)?;
        if !listed.is_active() {
            return Err(CalendarError::Inactive);
        }
        let start = api.calendar_bootstrap(&calendar.id).await?;
        let address = account
            .address(&listed.address_id)
            .ok_or(CalendarError::Inactive)?;
        let mine = start.passphrase.member_passphrases.iter();
        let mine = mine
            .clone()
            .find(|one| one.member_id == listed.id)
            .ok_or(CalendarError::Inactive)?;
        // A shared calendar's passphrase is signed by the member too, who
        // accepted it.
        let passphrase = open_calendar_passphrase(
            &mine.passphrase,
            &mine.signature,
            &address.keys,
            &address.public_keys(),
        )?;
        let mut keys = Vec::new();
        for key in &start.keys {
            match unlock_calendar_key(&key.private_key, &passphrase) {
                Ok(opened) if key.is_primary() => keys.insert(0, opened),
                Ok(opened) => keys.push(opened),
                Err(error) => tracing::debug!(%error, "a calendar key didn't unlock"),
            }
        }
        if keys.is_empty() {
            return Err(CalendarError::Inactive);
        }
        Ok(Self {
            id: calendar.id.clone(),
            member_id: listed.id.clone(),
            address_id: listed.address_id.clone(),
            writable: listed.may_write() && calendar.kind == CalendarKind::Personal,
            keys,
            settings: start.calendar_settings,
            settings_read: Instant::now(),
            cursor: None,
            loaded: Vec::new(),
            everything: false,
            events: BTreeMap::new(),
        })
    }

    /// Reads the settings again if what is known is older than this. Proton
    /// doesn't list changes of them with those of the events.
    pub async fn settings_within(
        &mut self,
        api: &ApiClient,
        age: std::time::Duration,
    ) -> Result<(), CalendarError> {
        if self.settings_read.elapsed() > age {
            self.settings = api.calendar_bootstrap(&self.id).await?.calendar_settings;
            self.settings_read = Instant::now();
        }
        Ok(())
    }

    /// The key new events are encrypted to.
    pub fn key(&self) -> &PrivateKey {
        &self.keys[0]
    }

    /// Opens an event's session keys.
    pub fn event_keys(
        &self,
        raw: &CalendarEvent,
        account: &AccountKeys,
    ) -> Result<EventKeys, proton_crypto::CryptoError> {
        let address = raw.address_id.as_ref().and_then(|id| account.address(id));
        let address_keys = address.map(|address| address.keys.as_slice());
        event_keys(raw, &self.keys, address_keys.unwrap_or_default())
    }

    /// Notes an event as it is now.
    pub fn keep(&mut self, raw: CalendarEvent, account: &AccountKeys, signers: &Signers) {
        let keys = self.event_keys(&raw, account);
        let mut read = read(&raw, &keys, |email| signers.keys(account, email));
        read.role = role(account, &read.event);
        self.events.insert(raw.id.clone(), Known { raw, read });
    }

    /// Notes several, after getting the keys of whoever signed them.
    pub async fn keep_all(
        &mut self,
        api: &ApiClient,
        account: &AccountKeys,
        signers: &Signers,
        mut events: Vec<CalendarEvent>,
    ) -> Result<(), CalendarError> {
        for event in &mut events {
            for page in 1.. {
                if event.attendees_info.more_attendees == 0 {
                    break;
                }
                let more = api.more_event_attendees(&self.id, &event.id, page).await?;
                if more.attendees.is_empty() {
                    break;
                }
                event.attendees_info.attendees.extend(more.attendees);
                event.attendees_info.more_attendees = more.more_attendees;
            }
        }
        let mut authors = std::collections::BTreeSet::new();
        for event in &events {
            for parts in [
                &event.shared_events,
                &event.calendar_events,
                &event.attendees_events,
            ] {
                let signed = parts.iter().filter(|part| part.is_signed());
                authors.extend(signed.map(|part| part.author.clone()));
            }
        }
        signers
            .load(api, account, authors.iter().map(String::as_str))
            .await?;
        for event in events {
            self.keep(event, account, signers);
        }
        Ok(())
    }

    /// Reads the events of these days, unless they were read before.
    pub async fn load(
        &mut self,
        api: &ApiClient,
        account: &AccountKeys,
        signers: &Signers,
        first: NaiveDate,
        last: NaiveDate,
    ) -> Result<(), CalendarError> {
        // One more on each side: a day begins at other times elsewhere.
        let (first, last) = (first - Duration::days(1), last + Duration::days(1));
        let Some((from, to)) = self.missing(first, last) else {
            return Ok(());
        };
        let stretches = stretches(from, to);
        if stretches.len() > MOST_STRETCHES {
            return self.load_everything(api, account, signers).await;
        }
        self.start(api).await?;
        for (from, to) in stretches {
            let window = window(from, to);
            let asked = EventsKind::ALL.map(|kind| pages(api, &self.id, &window, kind));
            let answers = futures_util::future::try_join_all(asked).await?;
            let events = answers.into_iter().flatten().collect();
            self.keep_all(api, account, signers, events).await?;
            self.note(from, to);
        }
        Ok(())
    }

    /// Reads every event, to search in or export.
    pub async fn load_everything(
        &mut self,
        api: &ApiClient,
        account: &AccountKeys,
        signers: &Signers,
    ) -> Result<(), CalendarError> {
        if self.everything {
            return Ok(());
        }
        self.start(api).await?;
        for page in 0.. {
            let events = api.all_calendar_events(&self.id, page).await?;
            let count = events.len();
            self.keep_all(api, account, signers, events).await?;
            if count < EVENTS_PAGE {
                break;
            }
        }
        self.everything = true;
        Ok(())
    }

    /// Notes where the calendar's changes are now, before its first events are
    /// read, so that no change is missed in between.
    async fn start(&mut self, api: &ApiClient) -> Result<(), CalendarError> {
        if self.cursor.is_none() {
            self.cursor = Some(api.latest_calendar_change(&self.id).await?);
        }
        Ok(())
    }

    /// Asks what changed since. Whether anything did.
    pub async fn refresh(
        &mut self,
        api: &ApiClient,
        account: &AccountKeys,
        signers: &Signers,
    ) -> Result<bool, CalendarError> {
        let Some(mut cursor) = self.cursor.clone() else {
            return Ok(false);
        };
        let mut changes = HashMap::new();
        let mut start_over = false;
        loop {
            let page = match api.calendar_changes(&self.id, &cursor).await {
                Ok(page) => page,
                // Proton forgets old positions.
                Err(ApiError::Api { .. }) => {
                    self.forget();
                    return Ok(true);
                }
                Err(error) => return Err(error.into()),
            };
            start_over |= page.refresh != 0;
            for change in page.calendar_events {
                changes.insert(change.id, change.action);
            }
            let onwards = page.more == 1 && page.cursor != cursor;
            cursor = page.cursor;
            if !onwards {
                break;
            }
        }
        if start_over || changes.len() > MOST_CHANGES {
            self.forget();
            return Ok(true);
        }
        let mut there = Vec::new();
        for (id, action) in &changes {
            if *action == EventChange::Deleted {
                continue;
            }
            match api.calendar_event(&self.id, id).await {
                Ok(event) => there.push(event),
                // Deleted since.
                Err(error) if error.is_not_found() => {}
                Err(error) => return Err(error.into()),
            }
        }
        for id in changes.keys() {
            self.events.remove(id);
        }
        self.keep_all(api, account, signers, there).await?;
        self.cursor = Some(cursor);
        Ok(!changes.is_empty())
    }

    /// Forgets all events, to read them again.
    pub fn forget(&mut self) {
        self.cursor = None;
        self.loaded.clear();
        self.everything = false;
        self.events.clear();
    }

    /// What of these days wasn't read yet, as one stretch.
    fn missing(&self, first: NaiveDate, last: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
        if self.everything {
            return None;
        }
        let (mut from, mut to) = (first, last);
        for (loaded_first, loaded_last) in &self.loaded {
            if *loaded_first <= from && *loaded_last >= from {
                from = *loaded_last + Duration::days(1);
            }
        }
        for (loaded_first, loaded_last) in self.loaded.iter().rev() {
            if *loaded_first <= to && *loaded_last >= to {
                to = *loaded_first - Duration::days(1);
            }
        }
        (from <= to).then_some((from, to))
    }

    /// Notes that these days were read.
    fn note(&mut self, mut first: NaiveDate, mut last: NaiveDate) {
        let day = Duration::days(1);
        self.loaded.retain(|(from, to)| {
            let apart = *to + day < first || *from > last + day;
            if !apart {
                first = first.min(*from);
                last = last.max(*to);
            }
            apart
        });
        self.loaded.push((first, last));
        self.loaded.sort();
    }

    /// What takes place on these days, in no order.
    pub fn found(&self, first: NaiveDate, last: NaiveDate, zone: Tz) -> Vec<Found> {
        // The repeats that other events are there instead of.
        let mut replaced: HashMap<&str, Vec<Moment>> = HashMap::new();
        for known in self.events.values() {
            if let Some(start) = known.read.event.replaces {
                replaced
                    .entry(known.raw.uid.as_str())
                    .or_default()
                    .push(start);
            }
        }
        let mut found = Vec::new();
        for known in self.events.values() {
            let event = &known.read.event;
            let gone = match event.replaces {
                Some(_) => None,
                None => replaced.get(known.raw.uid.as_str()),
            };
            for one in occurrences(event, first, last, zone) {
                let is_gone = |starts: &Vec<Moment>| starts.iter().any(|s| same(*s, one.start));
                if !gone.is_some_and(is_gone) {
                    found.push(self.shown(known, one));
                }
            }
        }
        found
    }

    /// A repeat of an event, as the user sees it.
    pub fn shown(&self, known: &Known, one: Occurrence) -> Found {
        let mut event = known.read.event.clone();
        event.start = one.start;
        event.end = one.end;
        Found {
            calendar: self.id.clone(),
            id: known.raw.id.clone(),
            event,
            unreadable: known.read.unreadable.clone(),
            doubt: known.read.doubt.clone(),
            role: known.read.role,
        }
    }

    /// The calendar's usual alerts for an event.
    pub fn usual_alerts(&self, all_day: bool) -> Vec<calendar_data::Alert> {
        let usual = if all_day {
            &self.settings.default_full_day_notifications
        } else {
            &self.settings.default_part_day_notifications
        };
        parts::read_alerts(usual)
    }
}

/// These days in parts that Proton takes in one request.
fn stretches(first: NaiveDate, last: NaiveDate) -> Vec<(NaiveDate, NaiveDate)> {
    let mut parts = Vec::new();
    let mut from = first;
    while from <= last {
        let to = last.min(from + Duration::days(WINDOW_DAYS - 1));
        parts.push((from, to));
        from = to + Duration::days(1);
    }
    parts
}

fn window(first: NaiveDate, last: NaiveDate) -> EventsWindow {
    let midnight = |day: NaiveDate| Moment::Day(day).instant(Tz::UTC).timestamp();
    EventsWindow {
        start: midnight(first).max(0),
        end: midnight(last + Duration::days(1)).max(0),
        timezone: "UTC".to_owned(),
    }
}

async fn pages(
    api: &ApiClient,
    id: &CalendarId,
    window: &EventsWindow,
    kind: EventsKind,
) -> Result<Vec<CalendarEvent>, ApiError> {
    let mut events = Vec::new();
    for page in 0.. {
        let answer = api.calendar_events(id, window, kind, page).await?;
        let empty = answer.events.is_empty();
        events.extend(answer.events);
        if answer.more != 1 || empty {
            break;
        }
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_asked_for_in_parts_that_proton_takes() {
        let day = |text: &str| text.parse::<NaiveDate>().expect("a day");
        let one = stretches(day("2030-01-01"), day("2030-04-03"));
        assert_eq!(one, [(day("2030-01-01"), day("2030-04-03"))]);
        let two = stretches(day("2030-01-01"), day("2030-04-04"));
        assert_eq!(
            two,
            [
                (day("2030-01-01"), day("2030-04-03")),
                (day("2030-04-04"), day("2030-04-04")),
            ]
        );
        for (first, last) in two {
            let asked = window(first, last);
            assert!(asked.end - asked.start <= WINDOW_DAYS * 24 * 60 * 60);
        }
    }
}
