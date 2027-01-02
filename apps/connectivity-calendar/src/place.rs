//! How commands and assistants name calendars and events.
//!
//! A calendar is `Personal`, `Work:Personal` with the account in front, or an
//! `id:…` from a listing. An event is always an `id:…`, which also says which
//! repeat is meant.

use std::sync::Arc;

use accounts_client::{AccountId, AccountInfo};
use calendar_data::{Moment, Tz, occurrences};
use chrono::Duration;

use crate::{Calendar, CalendarId, CalendarService, Entry, EventId, Hub, Problem, Shown};

/// An event, and what it takes to work with it.
#[derive(Clone)]
pub struct Place {
    /// Its account.
    pub account: AccountInfo,
    /// Its account's service.
    pub service: Arc<dyn CalendarService>,
    /// Its calendar.
    pub calendar: Calendar,
    /// The event, with the start and end of the repeat that is meant.
    pub entry: Entry,
}

/// A calendar's written ID.
#[must_use]
pub fn written_calendar(account: &AccountId, calendar: &CalendarId) -> String {
    format!("id:{account}/{}", calendar.0)
}

/// The written ID of an event, or of one of its repeats.
#[must_use]
pub fn written(shown: &Shown) -> String {
    let start = shown.entry.event.start.instant(Tz::UTC);
    let start = if shown.entry.event.all_day() {
        start.format("%Y%m%d")
    } else {
        start.format("%Y%m%dT%H%M%SZ")
    };
    let calendar = written_calendar(&shown.account.id, &shown.calendar.id);
    format!("{calendar}/{}/{start}", shown.entry.id.0)
}

/// The start in a written ID, as [`written`] put it there.
fn is_start(start: Moment, text: &str) -> bool {
    let instant = start.instant(Tz::UTC);
    let format = if start.is_day() {
        "%Y%m%d"
    } else {
        "%Y%m%dT%H%M%SZ"
    };
    instant.format(format).to_string() == text
}

/// Shows the repeat that starts then.
fn at_start(entry: &mut Entry, text: &str) -> Result<(), Problem> {
    if is_start(entry.event.start, text) {
        return Ok(());
    }
    let day = text.get(..8).unwrap_or_default();
    let day = chrono::NaiveDate::parse_from_str(day, "%Y%m%d").map_err(|_| Problem::EventGone)?;
    let around = Duration::days(1);
    let found = occurrences(&entry.event, day - around, day + around, Tz::UTC);
    let one = found.into_iter().find(|one| is_start(one.start, text));
    let one = one.ok_or(Problem::EventGone)?;
    (entry.event.start, entry.event.end) = (one.start, one.end);
    Ok(())
}

impl Hub {
    /// The calendar with this name or ID. Without one: where new events go.
    pub async fn find_calendar(
        &self,
        given: Option<&str>,
    ) -> Result<(AccountInfo, Calendar), Problem> {
        let given = given.map(str::trim).filter(|given| !given.is_empty());
        let Some(given) = given else {
            let account = self.first_account().await?;
            let calendars = self.service(&account.id).await?.calendars().await?;
            let mut usable: Vec<_> = calendars
                .into_iter()
                .map(|one| (account.clone(), one))
                .filter(|(_, one)| one.takes_events())
                .collect();
            if usable.is_empty() {
                // A new account has none, and another one may have.
                let all = self.calendars(None).await?;
                usable.extend(all.found.into_iter().filter(|(_, one)| one.takes_events()));
                if let (true, Some((_, problem))) =
                    (usable.is_empty(), all.failed.into_iter().next())
                {
                    return Err(problem);
                }
            }
            if usable.is_empty() {
                return Err(Problem::NoCalendar);
            }
            let default = usable.iter().position(|(_, one)| one.is_default);
            return Ok(usable.swap_remove(default.unwrap_or(0)));
        };
        if let Some(id) = given.strip_prefix("id:") {
            let (account, calendar) = id.split_once('/').ok_or(Problem::CalendarGone)?;
            let account = self.find_account(account).await?;
            let calendars = self.service(&account.id).await?.calendars().await?;
            let calendar = calendars.into_iter().find(|one| one.id.0 == calendar);
            return Ok((account, calendar.ok_or(Problem::CalendarGone)?));
        }
        let mut found = Vec::new();
        // The name itself may have a colon, so both ways are tried.
        if let Some((account, name)) = given.split_once(':')
            && let Ok(account) = self.find_account(account).await
        {
            let calendars = self.service(&account.id).await?.calendars().await?;
            let named = calendars.into_iter().filter(|one| is_named(one, name));
            found.extend(named.map(|one| (account.clone(), one)));
        }
        if found.is_empty() {
            let all = self.calendars(None).await?;
            // One that can't be asked may have it.
            if let Some((_, problem)) = all.failed.into_iter().next()
                && !all.found.iter().any(|(_, one)| is_named(one, given))
            {
                return Err(problem);
            }
            found = all.found;
            found.retain(|(_, one)| is_named(one, given));
        }
        match found.len() {
            0 => Err(Problem::other(format!("There is no calendar {given}."))),
            1 => Ok(found.swap_remove(0)),
            _ => Err(Problem::other(format!(
                "Several calendars are called {given}. Use an id from the list of calendars."
            ))),
        }
    }

    /// The event with this written ID, read again.
    pub async fn place(&self, given: &str) -> Result<Place, Problem> {
        let id = given.trim().strip_prefix("id:");
        let id = id.ok_or_else(|| Problem::input("Event", given, "id:… from a listing"))?;
        let mut parts = id.split('/');
        let (Some(account), Some(calendar), Some(event)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return Err(Problem::input("Event", given, "id:… from a listing"));
        };
        let (account, calendar) = self
            .find_calendar(Some(&format!("id:{account}/{calendar}")))
            .await?;
        let service = self.service(&account.id).await?;
        let event = EventId(event.to_owned());
        let mut entry = service.event(&calendar.id, &event).await?;
        if let Some(start) = parts.next() {
            at_start(&mut entry, start)?;
        }
        Ok(Place {
            account,
            service,
            calendar,
            entry,
        })
    }
}

fn is_named(calendar: &Calendar, name: &str) -> bool {
    calendar.name.to_lowercase() == name.trim().to_lowercase()
}

impl Place {
    /// The event as it is shown.
    #[must_use]
    pub fn shown(&self) -> Shown {
        Shown {
            account: self.account.clone(),
            calendar: self.calendar.clone(),
            entry: self.entry.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{day, shown, time};

    #[test]
    fn a_written_event_names_one_repeat() {
        let mut one = shown("Class", time("2027-01-14 18:00"), time("2027-01-14 19:00"));
        assert_eq!(
            written(&one),
            "id:id-one/cal-Personal==/event-Class==/20270114T170000Z"
        );
        let event = &mut one.entry.event;
        event.repeat = Some("FREQ=WEEKLY".parse().expect("a rule"));
        // In summer the clock in Oslo is another hour ahead.
        at_start(&mut one.entry, "20270617T160000Z").expect("it repeats then");
        assert_eq!(one.entry.event.start, time("2027-06-17 18:00"));
        assert_eq!(one.entry.event.end, time("2027-06-17 19:00"));
        for wrong in ["20270618T160000Z", "20270617", "x", ""] {
            let mut entry = one.entry.clone();
            assert_eq!(at_start(&mut entry, wrong), Err(Problem::EventGone));
        }
        let days = (day("2027-01-14"), day("2027-01-15"));
        let trip = shown("Trip", Moment::Day(days.0), Moment::Day(days.1));
        assert!(written(&trip).ends_with("/20270114"));
    }
}
