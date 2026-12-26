//! Every account's calendars together. When one fails, the others go on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Instant;

use accounts_client::{AccountId, AccountInfo, Accounts, App};
use calendar_data::{Answer, Event, Scope, Tz, occurrences, write_file};
use chrono::{Duration, NaiveDate};
use futures_util::future::join_all;
use tokio::sync::Mutex;

use crate::{
    Calendar, CalendarId, CalendarService, Entry, Place, Problem, Settings, services, words,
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

/// What several accounts answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Together<T> {
    /// What they found.
    pub found: Vec<T>,
    /// The accounts and calendars that couldn't answer, by name, and why.
    pub failed: Vec<(String, Problem)>,
}

impl<T> Default for Together<T> {
    fn default() -> Self {
        Self {
            found: Vec::new(),
            failed: Vec::new(),
        }
    }
}

impl<T> Together<T> {
    fn add(&mut self, other: Self) {
        self.found.extend(other.found);
        self.failed.extend(other.failed);
    }
}

/// What became of an event that was copied or moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// Its people aren't in the copy: nobody is told about it.
    pub without_people: bool,
}

/// The calendars of every account Calendar may use.
pub struct Hub {
    accounts: Accounts,
    folder: PathBuf,
    open: std::sync::Mutex<HashMap<AccountId, Arc<Mutex<Slot>>>>,
}

/// An account, opened once. Each has its own slot, so that a slow one doesn't
/// hold up the others.
#[derive(Default)]
struct Slot {
    service: Option<Arc<dyn CalendarService>>,
    /// When opening failed last, and why.
    failed: Option<(Instant, Problem)>,
}

impl Hub {
    /// Uses the accounts in Connectivity, and starts its service if need be.
    pub async fn connect() -> Result<Self, Problem> {
        let accounts = Accounts::connect(App::Calendar).await?;
        Ok(Self::new(accounts, crate::files::data_folder()))
    }

    /// Uses these accounts, and keeps the user's choices in `folder`.
    #[must_use]
    pub fn new(accounts: Accounts, folder: PathBuf) -> Self {
        Self {
            accounts,
            folder,
            open: std::sync::Mutex::default(),
        }
    }

    /// The way to Connectivity.
    #[must_use]
    pub fn accounts_client(&self) -> &Accounts {
        &self.accounts
    }

    /// The app's folder for its own files.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The user's choices.
    #[must_use]
    pub fn settings(&self) -> Settings {
        Settings::read(&self.folder)
    }

    /// The accounts, in the user's order.
    pub async fn accounts(&self) -> Result<Vec<AccountInfo>, Problem> {
        Ok(self.accounts.list().await?)
    }

    /// The account for new events: the default one, else the first that is
    /// signed in for calendars.
    pub async fn default_account(&self) -> Result<AccountInfo, Problem> {
        let mut listed = self.accounts().await?;
        let default = listed
            .iter()
            .position(|a| a.is_default(App::Calendar))
            .or_else(|| {
                listed
                    .iter()
                    .position(|a| a.is_signed_in_for(App::Calendar))
            });
        if listed.is_empty() {
            return Err(Problem::Account(
                "There is no account yet. Add one in Connectivity, or let Calendar use one there."
                    .to_owned(),
            ));
        }
        Ok(listed.swap_remove(default.unwrap_or(0)))
    }

    /// The account with this name, address or ID. Two services can have the
    /// same address, so its service may be after it: "ada@example.org (Proton)".
    pub async fn find_account(&self, given: &str) -> Result<AccountInfo, Problem> {
        find_account(self.accounts().await?, given)
    }

    /// An account's calendars at its service.
    pub async fn service(&self, account: &AccountId) -> Result<Arc<dyn CalendarService>, Problem> {
        let asked = Instant::now();
        let slot = Arc::clone(self.slots().entry(account.clone()).or_default());
        // Held while opening, so that two views don't open it twice.
        let mut slot = slot.lock().await;
        if let Some(service) = &slot.service {
            return Ok(Arc::clone(service));
        }
        // Whoever waited for an attempt that failed gets its answer.
        if let Some((when, problem)) = &slot.failed
            && *when >= asked
        {
            return Err(problem.clone());
        }
        let opened = match self.find_account(&account.0).await {
            Ok(account) => services::open(&self.accounts, &account).await,
            Err(problem) => Err(problem),
        };
        match opened {
            Ok(service) => {
                slot.service = Some(Arc::clone(&service));
                Ok(service)
            }
            Err(problem) => {
                slot.failed = Some((Instant::now(), problem.clone()));
                Err(problem)
            }
        }
    }

    /// Uses these calendars for an account, instead of opening it.
    #[cfg(test)]
    pub(crate) fn put(&self, account: &AccountId, service: Arc<dyn CalendarService>) {
        let slot = Slot {
            service: Some(service),
            failed: None,
        };
        self.slots()
            .insert(account.clone(), Arc::new(Mutex::new(slot)));
    }

    fn slots(&self) -> MutexGuard<'_, HashMap<AccountId, Arc<Mutex<Slot>>>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets accounts that are gone from Connectivity.
    pub fn forget_gone(&self, listed: &[AccountInfo]) {
        self.slots()
            .retain(|id, _| listed.iter().any(|account| account.id == *id));
    }

    /// An event's page at its service. Nothing is opened for it.
    #[must_use]
    pub fn web_page(&self, shown: &Shown) -> Option<String> {
        let slot = Arc::clone(self.slots().get(&shown.account.id)?);
        // Taken only while the account is opened for the first time.
        let slot = slot.try_lock().ok()?;
        Some(slot.service.as_ref()?.web_page(&shown.entry))
    }

    /// Asks accounts the same, all at once: the ones in combined views, or
    /// only one.
    async fn ask<T, F>(
        &self,
        only: Option<&AccountId>,
        question: impl Fn(AccountInfo, Arc<dyn CalendarService>) -> F,
    ) -> Result<Together<T>, Problem>
    where
        F: Future<Output = Result<Together<T>, Problem>>,
    {
        let mut accounts = self.accounts().await?;
        accounts.retain(|account| match only {
            Some(id) => account.id == *id,
            None => account.in_combined,
        });
        let asked = accounts.into_iter().map(|account| {
            let question = &question;
            async move {
                let name = account.title();
                let answer = match self.service(&account.id).await {
                    Ok(service) => question(account, service).await,
                    Err(problem) => Err(problem),
                };
                (name, answer)
            }
        });
        let mut together = Together::default();
        for (name, answer) in join_all(asked).await {
            match answer {
                Ok(found) => together.add(found),
                Err(problem) => together.failed.push((name, problem)),
            }
        }
        Ok(together)
    }

    /// The calendars of all accounts, or of one.
    pub async fn calendars(
        &self,
        only: Option<&AccountId>,
    ) -> Result<Together<(AccountInfo, Calendar)>, Problem> {
        self.ask(only, |account, service| async move {
            let calendars = service.calendars().await?.into_iter();
            Ok(Together {
                found: calendars.map(|one| (account.clone(), one)).collect(),
                failed: Vec::new(),
            })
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
        self.ask(only, |account, service| async move {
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
                let mine = service.addresses();
                let mut found = service.events(&calendar, today, last, zone).await?;
                found.retain(|entry| waits(&entry.event, &mine));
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

    /// Asks every account what changed. Whether anything did. An account that
    /// doesn't answer says so when it is looked at.
    pub async fn refresh(&self) -> Result<bool, Problem> {
        let answer = self
            .ask(None, |_, service| async move {
                Ok(Together {
                    found: vec![service.refresh().await?],
                    failed: Vec::new(),
                })
            })
            .await?;
        for (name, problem) in &answer.failed {
            tracing::info!(%name, %problem, "can't look for changes");
        }
        Ok(answer.found.contains(&true))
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
            return Err(Problem::Other(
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
            Some((title, why)) => Err(Problem::Other(format!("{title} was not copied: {why}"))),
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
            return Err(Problem::HasPeople);
        }
        let sent = self.copy(place, account, calendar).await?;
        let start = place.entry.event.start;
        let deleted = place.service.delete(from, id, start, Scope::All).await;
        deleted.map_err(|problem| {
            Problem::Other(format!(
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

/// Whether an event waits for an answer from one of these addresses.
fn waits(event: &Event, mine: &[String]) -> bool {
    let is_mine = |email: &str| mine.iter().any(|one| one.eq_ignore_ascii_case(email));
    let invited = event
        .organizer
        .as_ref()
        .is_some_and(|organizer| !is_mine(&organizer.email));
    let mut people = event.people.iter();
    invited
        && !event.cancelled
        && people.any(|person| is_mine(&person.email) && person.answer == Answer::None)
}

fn find_account(listed: Vec<AccountInfo>, given: &str) -> Result<AccountInfo, Problem> {
    if let Some(exact) = listed.iter().find(|a| a.id.0 == given) {
        return Ok(exact.clone());
    }
    let wanted = given.trim().to_lowercase();
    let mut fitting: Vec<AccountInfo> = listed
        .into_iter()
        .filter(|a| {
            let with_service = format!("{} ({})", a.email, a.service.name());
            [&a.name, &a.email, &a.title(), &with_service]
                .into_iter()
                .any(|one| one.to_lowercase() == wanted)
        })
        .collect();
    match fitting.len() {
        0 => Err(Problem::Account(format!("There is no account {given}."))),
        1 => Ok(fitting.swap_remove(0)),
        _ => {
            let titles: Vec<String> = fitting
                .iter()
                .map(|a| format!("{} ({})", a.email, a.service.name()))
                .collect();
            Err(Problem::Account(format!(
                "Several accounts are called {given}. Use one of these: {}.",
                titles.join(", ")
            )))
        }
    }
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
    fn accounts_are_found_by_name_address_and_service() {
        let mut named = crate::testing::account("ada");
        named.name = "Work".to_owned();
        let other = crate::testing::account("bob");
        let find = |given: &str| find_account(vec![named.clone(), other.clone()], given);
        for given in [
            "id-ada",
            "work",
            "Ada@example.org",
            "Work (Proton)",
            "ada@example.org (proton)",
        ] {
            assert_eq!(find(given).expect("is found").id, named.id, "{given}");
        }
        assert!(find("carl").is_err());

        let mut same = other.clone();
        same.name = named.name.clone();
        let problem = find_account(vec![named.clone(), same], "Work").expect_err("two fit");
        assert_eq!(
            problem.to_string(),
            "Several accounts are called Work. Use one of these: \
             ada@example.org (Proton), bob@example.org (Proton)."
        );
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
    fn only_others_invitations_wait_for_an_answer() {
        let mut event = shown("Call", time("2027-01-14 18:00"), time("2027-01-14 19:00"))
            .entry
            .event;
        let mine = ["Me@example.org".to_owned()];
        event.people = vec![person("me@example.org", Answer::None)];
        assert!(!waits(&event, &mine), "nobody invited the user");
        event.organizer = Some(person("other@example.org", Answer::Yes));
        assert!(waits(&event, &mine));
        event.people[0].answer = Answer::Maybe;
        assert!(!waits(&event, &mine));
        event.people[0].answer = Answer::None;
        event.organizer = Some(person("me@example.org", Answer::Yes));
        assert!(!waits(&event, &mine), "the user's own event");
    }
}
