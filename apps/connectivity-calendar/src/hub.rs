//! Every account's calendars together. When one fails, the others go on.

use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;

use accounts_client::{AccountId, AccountInfo, Accounts, App};
use app_core::Behind;
use calendar_data::{Answer, Event, Role, Scope, Tz, occurrences, write_file};
use chrono::{Duration, NaiveDate};
use futures_util::future::join_all;

use crate::{
    Calendar, CalendarId, CalendarService, Entry, Place, Problem, Settings, services::Calendars,
    words,
};

/// How far ahead invitations are looked for, in days.
const AHEAD: i64 = 180;

/// An event as the user sees it: with its account and calendar.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// Its account.
    pub account: AccountInfo,
    /// Its calendar.
    pub calendar: Calendar,
    /// The event.
    pub entry: Entry,
}

impl Shown {
    /// Whether the user may change it. An invitation is of whoever invites.
    #[must_use]
    pub fn can_change(&self) -> bool {
        self.calendar.writable && matches!(self.entry.role, Role::Alone | Role::Host)
    }

    /// Whether the user may delete it.
    #[must_use]
    pub fn can_delete(&self) -> bool {
        self.calendar.writable && self.entry.role != Role::Onlooker
    }

    /// The user's answer, if they can give another one.
    #[must_use]
    pub fn own_answer(&self) -> Option<Answer> {
        match self.entry.role {
            Role::Guest(answer) if self.calendar.writable && !self.entry.event.cancelled => {
                Some(answer)
            }
            _ => None,
        }
    }
}

/// What several accounts answered.
pub type Together<T> = app_core::Together<T, Problem>;

/// What became of an event that was copied or moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// Its people aren't in the copy: nobody is told about it.
    pub without_people: bool,
}

/// The calendars of every account Calendar may use. What every app does with
/// its accounts is in [`app_core::Hub`].
pub struct Hub(app_core::Hub<Calendars>);

impl Deref for Hub {
    type Target = app_core::Hub<Calendars>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Behind for Hub {
    type Problem = Problem;

    async fn connect() -> Result<Self, Problem> {
        let hub = app_core::Hub::connect(App::Calendar, crate::data_folder(), Calendars);
        Ok(Self(hub.await?))
    }

    fn accounts_client(&self) -> &Accounts {
        self.0.accounts_client()
    }

    fn forget_gone(&self, accounts: &[AccountInfo]) {
        self.0.forget_gone(accounts);
    }

    async fn refresh(&self) -> Result<bool, Problem> {
        let answer = self
            .ask_each(None, |_, service| async move {
                Ok(vec![service.refresh().await?].into())
            })
            .await?;
        for (name, problem) in &answer.failed {
            tracing::info!(%name, %problem, "can't look for changes");
        }
        Ok(answer.found.contains(&true))
    }
}

impl Hub {
    /// Uses these accounts, and keeps the user's choices in `folder`.
    #[must_use]
    pub fn new(accounts: Accounts, folder: PathBuf) -> Self {
        Self(app_core::Hub::new(
            App::Calendar,
            accounts,
            folder,
            Calendars,
        ))
    }

    /// The user's choices.
    #[must_use]
    pub fn settings(&self) -> Settings {
        Settings::read(self.folder())
    }

    /// Asks accounts the same, all at once: the ones in combined views, or
    /// only one.
    async fn ask_each<T, F>(
        &self,
        only: Option<&AccountId>,
        question: impl Fn(AccountInfo, Arc<dyn CalendarService>) -> F,
    ) -> Result<Together<T>, Problem>
    where
        F: Future<Output = Result<Together<T>, Problem>>,
    {
        let whom = |account: &AccountInfo| match only {
            Some(id) => account.id == *id,
            None => account.in_combined,
        };
        self.ask(whom, question).await
    }

    /// The calendars of all accounts, or of one.
    pub async fn calendars(
        &self,
        only: Option<&AccountId>,
    ) -> Result<Together<(AccountInfo, Calendar)>, Problem> {
        self.ask_each(only, |account, service| async move {
            let calendars = service.calendars().await?.into_iter();
            let found: Vec<_> = calendars.map(|one| (account.clone(), one)).collect();
            Ok(found.into())
        })
        .await
    }

    /// Asks each calendar that the user wants to see for events.
    async fn events_of<F>(
        &self,
        only: Option<&AccountId>,
        question: impl Fn(Arc<dyn CalendarService>, CalendarId) -> F,
    ) -> Result<Together<Shown>, Problem>
    where
        F: Future<Output = Result<Vec<Entry>, Problem>>,
    {
        let question = &question;
        self.ask_each(only, |account, service| async move {
            let calendars = service.calendars().await?.into_iter();
            let asked = calendars.filter(|one| one.shown && one.usable).map(|one| {
                let answer = question(Arc::clone(&service), one.id.clone());
                async move { (one, answer.await) }
            });
            let mut together = Together::default();
            for (calendar, answer) in join_all(asked).await {
                match answer {
                    Ok(entries) => together
                        .found
                        .extend(entries.into_iter().map(|entry| Shown {
                            account: account.clone(),
                            calendar: calendar.clone(),
                            entry,
                        })),
                    Err(problem) => {
                        let name = words::calendar_in(&calendar, &account);
                        together.failed.push((name, problem));
                    }
                }
            }
            Ok(together)
        })
        .await
    }

    /// What takes place from one day to another, in order. Calendars the user
    /// hides are left out.
    pub async fn events(
        &self,
        first: NaiveDate,
        last: NaiveDate,
        zone: Tz,
        only: Option<&AccountId>,
    ) -> Result<Together<Shown>, Problem> {
        let mut together = self
            .events_of(only, |service, calendar| async move {
                service.events(&calendar, first, last, zone).await
            })
            .await?;
        in_order(&mut together.found, zone);
        Ok(together)
    }

    /// The events that have every word in their title, place, note or people.
    /// Each is there once, as it takes place next after `today`. Those to come
    /// are first, then those that have been, the last one first.
    pub async fn search(
        &self,
        words: &str,
        today: NaiveDate,
        zone: Tz,
    ) -> Result<Together<Shown>, Problem> {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Ok(Together::default());
        }
        let mut together = self
            .events_of(None, |service, calendar| async move {
                service.everything(&calendar).await
            })
            .await?;
        together.found.retain(|one| fits(&one.entry.event, &words));
        for one in &mut together.found {
            to_next(&mut one.entry.event, today, zone);
        }
        in_order(&mut together.found, zone);
        let past = |one: &Shown| one.entry.event.start.seen_in(zone).date() < today;
        let (mut before, mut found): (Vec<Shown>, _) = together.found.into_iter().partition(past);
        before.reverse();
        found.extend(before);
        together.found = found;
        Ok(together)
    }

    /// Invitations of the next half year that wait for the user's answer. Each
    /// is there once, however often it repeats.
    pub async fn invitations(
        &self,
        today: NaiveDate,
        zone: Tz,
    ) -> Result<Together<Shown>, Problem> {
        let mut together = self
            .events_of(None, |service, calendar| async move {
                let last = today + Duration::days(AHEAD);
                let mut found = service.events(&calendar, today, last, zone).await?;
                found.retain(waits);
                Ok(found)
            })
            .await?;
        in_order(&mut together.found, zone);
        let mut seen = Vec::new();
        together.found.retain(|one| {
            let new = !seen.contains(&one.entry.id);
            if new {
                seen.push(one.entry.id.clone());
            }
            new
        });
        Ok(together)
    }

    /// Copies an event with all its repeats to a calendar, also of another
    /// account.
    pub async fn copy(
        &self,
        place: &Place,
        account: &AccountId,
        calendar: &CalendarId,
    ) -> Result<Sent, Problem> {
        if place.entry.unreadable.is_some() {
            return Err(Problem::other(
                "Some of this event can't be read, so it can't be copied.".to_owned(),
            ));
        }
        let to = self.service(account).await?;
        let from = &place.service;
        // The first of its repeats, whichever the user looked at.
        let whole = from.event(&place.calendar.id, &place.entry.id).await?.event;
        let usual = from.usual(&place.calendar.id).await?;
        let explicit = |mut event: Event| {
            // What is usual there may be something else.
            let usual = if event.all_day() {
                &usual.day_alerts
            } else {
                &usual.alerts
            };
            event.alerts.get_or_insert_with(|| usual.clone());
            // Nobody is invited to a copy.
            event.organizer = None;
            event.people.clear();
            event
        };
        let without_people = whole.has_people();
        if whole.repeat.is_none() && whole.replaces.is_none() {
            to.create(calendar, explicit(whole)).await?;
            return Ok(Sent { without_people });
        }
        // A repeating event comes with the repeats that were changed.
        let mut family = from.everything(&place.calendar.id).await?;
        family.retain(|entry| entry.event.uid == whole.uid);
        let uid = format!(
            "{}-copy-{}",
            whole.uid,
            chrono::Utc::now().timestamp_millis()
        );
        let family: Vec<Event> = family
            .into_iter()
            .map(|entry| {
                let mut event = explicit(entry.event);
                event.uid.clone_from(&uid);
                event
            })
            .collect();
        let file = write_file(&place.calendar.name, "", Tz::UTC, &family);
        let imported = to.import(calendar, &file, Tz::UTC).await?;
        match imported.left_out.into_iter().next() {
            Some((title, why)) => Err(Problem::other(format!("{title} was not copied: {why}"))),
            None => Ok(Sent { without_people }),
        }
    }

    /// Moves an event with all its repeats to a calendar, also of another
    /// account.
    pub async fn move_to(
        &self,
        place: &Place,
        account: &AccountId,
        calendar: &CalendarId,
    ) -> Result<Sent, Problem> {
        let (from, id) = (&place.calendar.id, &place.entry.id);
        if !place.calendar.writable {
            return Err(Problem::ReadOnly);
        }
        if place.account.id == *account {
            place.service.move_to(from, id, calendar).await?;
            return Ok(Sent {
                without_people: false,
            });
        }
        if place.entry.event.has_people() {
            return Err(Problem::other(
                "An event with other people can only move within its account.".to_owned(),
            ));
        }
        let sent = self.copy(place, account, calendar).await?;
        let start = place.entry.event.start;
        let deleted = place.service.delete(from, id, start, Scope::All).await;
        deleted.map_err(|problem| {
            Problem::other(format!(
                "The event was copied, but the first one is still there. {problem}"
            ))
        })?;
        Ok(sent)
    }

    /// Reads an event again as the user saw it, to change it.
    pub async fn place_of(&self, shown: &Shown) -> Result<Place, Problem> {
        Ok(Place {
            service: self.service(&shown.account.id).await?,
            account: shown.account.clone(),
            calendar: shown.calendar.clone(),
            entry: shown.entry.clone(),
        })
    }
}

/// By start, whole days first, then by title.
fn in_order(found: &mut [Shown], zone: Tz) {
    found.sort_by_cached_key(|one| {
        let event = &one.entry.event;
        let start = event.start.seen_in(zone);
        (start, !event.all_day(), event.title.to_lowercase())
    });
}

/// Whether an event has every word.
fn fits(event: &Event, words: &[String]) -> bool {
    let people = event.people.iter().chain(&event.organizer);
    let people = people.flat_map(|person| [Some(&person.email), person.name.as_ref()]);
    let texts = [&event.title, &event.place, &event.note];
    let texts: Vec<String> = texts
        .into_iter()
        .chain(people.flatten())
        .map(|text| text.to_lowercase())
        .collect();
    words
        .iter()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}

/// Shows a repeating event as it takes place next. One that is over stays as it
/// was the first time.
fn to_next(event: &mut Event, today: NaiveDate, zone: Tz) {
    if event.repeat.is_none() {
        return;
    }
    // Repeats every few years exist too.
    for days in [31, 400, 4000] {
        let last = today + Duration::days(days);
        if let Some(next) = occurrences(event, today, last, zone).first() {
            (event.start, event.end) = (next.start, next.end);
            return;
        }
    }
}

/// Whether an event waits for the user's answer.
fn waits(entry: &Entry) -> bool {
    entry.role == Role::Guest(Answer::None) && !entry.event.cancelled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{day, shown, time};
    use crate::{Moment, Person};

    fn person(email: &str, answer: Answer) -> Person {
        Person {
            email: email.to_owned(),
            name: None,
            optional: false,
            answer,
            token: None,
        }
    }

    #[test]
    fn whole_days_come_before_times() {
        let mut found = vec![
            shown("b", time("2027-01-14 18:00"), time("2027-01-14 19:00")),
            shown("a", time("2027-01-14 18:00"), time("2027-01-14 19:00")),
            shown("early", time("2027-01-14 00:00"), time("2027-01-14 01:00")),
            shown(
                "trip",
                Moment::Day(day("2027-01-14")),
                Moment::Day(day("2027-01-15")),
            ),
        ];
        in_order(&mut found, Tz::Europe__Oslo);
        let titles: Vec<&str> = found.iter().map(|one| &*one.entry.event.title).collect();
        assert_eq!(titles, ["trip", "early", "a", "b"]);
    }

    #[test]
    fn a_search_looks_at_all_texts() {
        let mut event = shown("Dinner", time("2027-01-14 18:00"), time("2027-01-14 19:00"))
            .entry
            .event;
        event.place = "Test place".to_owned();
        event
            .people
            .push(person("contact@example.org", Answer::Yes));
        let has = |text: &str| {
            let words: Vec<String> = text.split(' ').map(str::to_owned).collect();
            fits(&event, &words)
        };
        assert!(has("dinner") && has("place dinner") && has("contact@"));
        assert!(!has("dinner lunch"));
    }

    #[test]
    fn a_repeating_event_is_found_where_it_is_next() {
        let mut event = shown("Class", time("2020-01-06 18:00"), time("2020-01-06 19:00"))
            .entry
            .event;
        event.repeat = Some("FREQ=WEEKLY".parse().expect("a rule"));
        to_next(&mut event, day("2027-01-14"), Tz::Europe__Oslo);
        assert_eq!(event.start, time("2027-01-18 18:00"));
        // Every four years, on the day that only those have.
        (event.start, event.end) = (time("2020-02-29 18:00"), time("2020-02-29 19:00"));
        event.repeat = Some("FREQ=YEARLY".parse().expect("a rule"));
        to_next(&mut event, day("2027-01-14"), Tz::Europe__Oslo);
        assert_eq!(event.start, time("2028-02-29 18:00"));
        event.repeat = Some("FREQ=DAILY;COUNT=2".parse().expect("a rule"));
        (event.start, event.end) = (time("2020-01-06 18:00"), time("2020-01-06 19:00"));
        to_next(&mut event, day("2027-01-14"), Tz::Europe__Oslo);
        assert_eq!(event.start, time("2020-01-06 18:00"));
    }

    #[test]
    fn only_open_invitations_wait_for_an_answer() {
        let shown = shown("Call", time("2027-01-14 18:00"), time("2027-01-14 19:00"));
        let mut entry = shown.entry;
        for (role, open) in [
            (Role::Alone, false),
            (Role::Host, false),
            (Role::Onlooker, false),
            (Role::Guest(Answer::Maybe), false),
            (Role::Guest(Answer::None), true),
        ] {
            entry.role = role;
            assert_eq!(waits(&entry), open, "{role:?}");
        }
        entry.event.cancelled = true;
        assert!(!waits(&entry));
    }
}
