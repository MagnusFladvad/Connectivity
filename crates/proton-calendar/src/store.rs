//! An account's calendars, and finding what is in them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use calendar_data::{Event, Tz};
use chrono::NaiveDate;
use proton_api::{ApiClient, ApiError, Calendar, CalendarEvent, CalendarEventId, CalendarId};
use proton_auth::AccountKeys;
use proton_crypto::{PublicKey, import_public_key};
use proton_mail::Mailbox;

use crate::opened::Opened;
use crate::{CalendarError, Role};

/// Something that takes place: an event, or one repeat of it.
#[derive(Clone, Debug)]
pub struct Found {
    /// Its calendar.
    pub calendar: CalendarId,
    /// The event. All its repeats share this.
    pub id: CalendarEventId,
    /// The event, with the start and end of this repeat.
    pub event: Event,
    /// Why some of it can't be read.
    pub unreadable: Option<String>,
    /// Why it may not be from whom it says.
    pub doubt: Option<String>,
    /// Who the user is in it.
    pub role: Role,
}

/// The public keys of people whose events are in the account's calendars.
#[derive(Default)]
pub(crate) struct Signers(Mutex<HashMap<String, Option<Vec<PublicKey>>>>);

impl Signers {
    /// The keys of an address, or `None` if Proton doesn't give them.
    pub fn keys(&self, account: &AccountKeys, email: &str) -> Option<Vec<PublicKey>> {
        account.own_public_keys(email).or_else(|| {
            let others = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            others.get(&email.to_ascii_lowercase()).cloned().flatten()
        })
    }

    /// Gets the keys of addresses that aren't known yet.
    pub async fn load(
        &self,
        api: &ApiClient,
        account: &AccountKeys,
        emails: impl Iterator<Item = &str>,
    ) -> Result<(), CalendarError> {
        let mut unknown: Vec<String> = {
            let others = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            emails
                .filter(|email| !email.is_empty() && account.own_public_keys(email).is_none())
                .map(str::to_ascii_lowercase)
                .filter(|email| !others.contains_key(email))
                .collect()
        };
        unknown.sort();
        unknown.dedup();
        for email in unknown {
            let keys = match api.public_keys(&email).await {
                Ok(keys) => {
                    let read = keys
                        .iter()
                        .filter_map(|key| import_public_key(&key.public_key).ok());
                    Some(read.collect::<Vec<_>>()).filter(|keys| !keys.is_empty())
                }
                Err(ApiError::Api { .. }) => None,
                Err(error) => return Err(error.into()),
            };
            let mut others = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            others.insert(email, keys);
        }
        Ok(())
    }
}

type Shelf = HashMap<CalendarId, Arc<tokio::sync::Mutex<Opened>>>;

/// An account's calendars.
pub struct Calendars {
    pub(crate) api: Arc<ApiClient>,
    pub(crate) account: AccountKeys,
    pub(crate) signers: Signers,
    /// Sends the emails to the people of events.
    pub(crate) mail: Mailbox,
    pub(crate) list: tokio::sync::Mutex<Option<Arc<Vec<Calendar>>>>,
    open: Mutex<Shelf>,
}

impl Calendars {
    /// For an account. Sends nothing yet.
    #[must_use]
    pub fn new(api: Arc<ApiClient>, account: AccountKeys) -> Self {
        Self {
            mail: Mailbox::new(api.clone(), account.clone()),
            api,
            account,
            signers: Signers::default(),
            list: tokio::sync::Mutex::default(),
            open: Mutex::default(),
        }
    }

    fn shelf(&self) -> std::sync::MutexGuard<'_, Shelf> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The calendars as Proton lists them, read once.
    pub(crate) async fn listed(&self) -> Result<Arc<Vec<Calendar>>, CalendarError> {
        let mut list = self.list.lock().await;
        if let Some(known) = &*list {
            return Ok(known.clone());
        }
        let read = Arc::new(self.api.calendars().await?);
        *list = Some(read.clone());
        Ok(read)
    }

    /// Forgets the list, so that the next look reads it again.
    pub(crate) async fn relist(&self) {
        *self.list.lock().await = None;
    }

    /// Closes a calendar that changed or is gone.
    pub(crate) fn close(&self, id: &CalendarId) {
        self.shelf().remove(id);
    }

    /// Opens a calendar, unless it is open.
    pub(crate) async fn opened(
        &self,
        id: &CalendarId,
    ) -> Result<Arc<tokio::sync::Mutex<Opened>>, CalendarError> {
        if let Some(open) = self.shelf().get(id) {
            return Ok(open.clone());
        }
        let list = self.listed().await?;
        let calendar = list.iter().find(|calendar| calendar.id == *id);
        let calendar = calendar.ok_or(CalendarError::NoCalendar)?;
        let opened = Opened::open(&self.api, &self.account, calendar).await?;
        let opened = Arc::new(tokio::sync::Mutex::new(opened));
        // Another task may have opened it meanwhile: both use the first.
        Ok(self.shelf().entry(id.clone()).or_insert(opened).clone())
    }

    /// What takes place in a calendar from one day to another, as seen in a
    /// time zone, in no order.
    ///
    /// Proton finds a repeat that was moved far away by its new time. So a
    /// month may still show it at its old time, until the other month was
    /// looked at too or everything was read.
    pub async fn events(
        &self,
        id: &CalendarId,
        first: NaiveDate,
        last: NaiveDate,
        zone: Tz,
    ) -> Result<Vec<Found>, CalendarError> {
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        opened
            .load(&self.api, &self.account, &self.signers, first, last)
            .await?;
        Ok(opened.found(first, last, zone))
    }

    /// Every event of a calendar, each once, however often it repeats.
    pub async fn everything(&self, id: &CalendarId) -> Result<Vec<Found>, CalendarError> {
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        opened
            .load_everything(&self.api, &self.account, &self.signers)
            .await?;
        let found = opened.events.values().map(|known| {
            let event = &known.read.event;
            let first = calendar_data::Occurrence {
                start: event.start,
                end: event.end,
                number: 1,
            };
            opened.shown(known, first)
        });
        Ok(found.collect())
    }

    /// One event, read from Proton again. Its start is that of its first
    /// repeat.
    pub async fn event(
        &self,
        id: &CalendarId,
        event: &CalendarEventId,
    ) -> Result<Found, CalendarError> {
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        let raw = self.api.calendar_event(id, event).await;
        let raw = raw.map_err(CalendarError::from_event)?;
        let uid = raw.uid.clone();
        opened
            .keep_all(&self.api, &self.account, &self.signers, vec![raw])
            .await?;
        let known = &opened.events[event];
        if known.read.event.repeat.is_some() || known.read.event.replaces.is_some() {
            self.family(&mut opened, &uid).await?;
        }
        let known = opened.events.get(event).ok_or(CalendarError::NoEvent)?;
        let start = calendar_data::Occurrence {
            start: known.read.event.start,
            end: known.read.event.end,
            number: 1,
        };
        Ok(opened.shown(known, start))
    }

    /// Reads a repeating event and all that is there instead of its repeats.
    pub(crate) async fn family(
        &self,
        opened: &mut Opened,
        uid: &str,
    ) -> Result<Vec<CalendarEventId>, CalendarError> {
        let mut events: Vec<CalendarEvent> = Vec::new();
        for page in 0.. {
            let more = self
                .api
                .calendar_events_named(&opened.id, uid, page)
                .await?;
            let count = more.len();
            events.extend(more);
            if count < proton_api::EVENTS_PAGE {
                break;
            }
        }
        let ids: Vec<_> = events.iter().map(|event| event.id.clone()).collect();
        // Those that were deleted elsewhere are gone.
        opened
            .events
            .retain(|id, known| known.raw.uid != uid || ids.contains(id));
        opened
            .keep_all(&self.api, &self.account, &self.signers, events)
            .await?;
        Ok(ids)
    }

    /// Asks Proton what changed in the calendars that are open, and forgets
    /// their list. Whether anything changed in them.
    pub async fn refresh(&self) -> Result<bool, CalendarError> {
        self.relist().await;
        let listed = self.listed().await?;
        let open: Vec<_> = self.shelf().clone().into_iter().collect();
        let mut changed = false;
        for (id, opened) in open {
            if !listed.iter().any(|calendar| calendar.id == id) {
                self.close(&id);
                changed = true;
                continue;
            }
            let mut opened = opened.lock().await;
            changed |= opened
                .refresh(&self.api, &self.account, &self.signers)
                .await?;
        }
        Ok(changed)
    }
}
