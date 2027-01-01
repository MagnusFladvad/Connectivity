//! What commands and assistants do to events, as the window does it.

use std::path::Path;

use calendar_data::{Answer, Role, Scope};

use crate::input::{Fields, read_color};
use crate::{CalendarChange, Draft, Hub, Imported, NewCalendar, Place, Problem, Shown};

/// The most a calendar file may hold. Services take no more.
const LARGEST_FILE: u64 = 10_000_000;

/// Whether an event takes place several times, so that a change must say which
/// it is for.
#[must_use]
pub fn is_repeating(shown: &Shown) -> bool {
    let event = &shown.entry.event;
    event.repeat.is_some() || event.replaces.is_some()
}

/// Reads which repeats are meant. An event that doesn't repeat needs none.
fn scope_of(place: &Place, scope: Option<Scope>) -> Result<Scope, Problem> {
    match scope {
        Some(scope) => Ok(scope),
        // An invitation goes as a whole.
        None if matches!(place.entry.role, Role::Guest(_)) => Ok(Scope::All),
        None if is_repeating(&place.shown()) => Err(Problem::other(
            "This event repeats. Say whether it is about this one, later ones or all.".to_owned(),
        )),
        None => Ok(Scope::All),
    }
}

/// Reads a calendar file of the user.
pub fn read_calendar_file(path: &Path) -> Result<String, Problem> {
    let local = |why: &dyn std::fmt::Display| Problem::local(format!("{}: {why}", path.display()));
    let about = std::fs::metadata(path).map_err(|error| local(&error))?;
    if about.len() > LARGEST_FILE {
        return Err(local(&"it is larger than 10 MB"));
    }
    std::fs::read_to_string(path).map_err(|error| local(&error))
}

impl Hub {
    /// Adds an event to the calendar with this name, or to the usual one.
    pub async fn add_event(
        &self,
        calendar: Option<&str>,
        fields: &Fields,
    ) -> Result<Shown, Problem> {
        let (account, calendar) = self.find_calendar(calendar).await?;
        let service = self.service(&account.id).await?;
        let minutes = service.usual(&calendar.id).await?.minutes;
        let zone = self.settings().zone();
        let event = fields.draft(minutes, zone, service.colors())?.event()?;
        let id = service.create(&calendar.id, event).await?;
        let entry = service.event(&calendar.id, &id).await?;
        Ok(Shown {
            account,
            calendar,
            entry,
        })
    }

    /// Changes the event with this written ID.
    pub async fn change_event(
        &self,
        event: &str,
        fields: &Fields,
        scope: Option<Scope>,
    ) -> Result<Shown, Problem> {
        let place = self.place(event).await?;
        let scope = scope_of(&place, scope)?;
        let shown = place.entry.event.start;
        let mut draft = Draft::of(&place.entry.event, self.settings().zone());
        let minutes = place.service.usual(&place.calendar.id).await?.minutes;
        fields.apply(&mut draft, minutes, place.service.colors())?;
        let changed = draft.event()?;
        let (start, end) = (changed.start, changed.end);
        let (calendar, id) = (&place.calendar.id, &place.entry.id);
        let changed = place.service.change(calendar, id, shown, changed, scope);
        let id = changed.await?;
        let mut entry = place.service.event(calendar, &id).await?;
        (entry.event.start, entry.event.end) = (start, end);
        Ok(Shown {
            entry,
            ..place.shown()
        })
    }

    /// Deletes the event with this written ID. Gives what it was.
    pub async fn delete_event(&self, event: &str, scope: Option<Scope>) -> Result<Shown, Problem> {
        let place = self.place(event).await?;
        let scope = scope_of(&place, scope)?;
        let (calendar, id) = (&place.calendar.id, &place.entry.id);
        let start = place.entry.event.start;
        place.service.delete(calendar, id, start, scope).await?;
        Ok(place.shown())
    }

    /// Answers the invitation with this written ID.
    pub async fn answer_event(&self, event: &str, answer: Answer) -> Result<Shown, Problem> {
        self.answer(&self.place(event).await?.shown(), answer).await
    }

    /// Answers an invitation. Gives it as it is now.
    pub async fn answer(&self, shown: &Shown, answer: Answer) -> Result<Shown, Problem> {
        let service = self.service(&shown.account.id).await?;
        let (calendar, id) = (&shown.calendar.id, &shown.entry.id);
        service.answer(calendar, id, answer).await?;
        let mut entry = service.event(calendar, id).await?;
        let (start, end) = (shown.entry.event.start, shown.entry.event.end);
        (entry.event.start, entry.event.end) = (start, end);
        Ok(Shown {
            entry,
            ..shown.clone()
        })
    }

    /// Makes a calendar, or follows `link`, in an account or the usual one.
    pub async fn add_calendar(
        &self,
        account: Option<&str>,
        name: &str,
        about: &str,
        color: Option<&str>,
        link: Option<&str>,
    ) -> Result<String, Problem> {
        let account = self.account_or_default(account).await?;
        let service = self.service(&account.id).await?;
        let colors = service.colors();
        let new = NewCalendar {
            name: name.to_owned(),
            about: about.to_owned(),
            color: read_color(colors, color.unwrap_or(colors[0].1))?.to_owned(),
            address: None,
            link: link.map(ToOwned::to_owned),
        };
        let id = service.create_calendar(&new).await?;
        Ok(crate::written_calendar(&account.id, &id))
    }

    /// The account with this name, or the usual one.
    pub async fn account_or_default(
        &self,
        given: Option<&str>,
    ) -> Result<accounts_client::AccountInfo, Problem> {
        match given {
            Some(given) => self.find_account(given).await,
            None => self.first_account().await,
        }
    }

    /// Adds the public holidays of a country, found by its name. If a country
    /// has several languages, one must be named.
    pub async fn add_holidays(
        &self,
        account: Option<&str>,
        country: &str,
        language: Option<&str>,
        color: Option<&str>,
    ) -> Result<(), Problem> {
        let account = self.account_or_default(account).await?;
        let service = self.service(&account.id).await?;
        let colors = service.colors();
        let color = read_color(colors, color.unwrap_or(colors[0].1))?;
        let same = |one: &str, other: &str| one.to_lowercase() == other.trim().to_lowercase();
        let mut found = service.holidays().await?;
        found.retain(|one| {
            same(&one.country, country) && language.is_none_or(|given| same(&one.language, given))
        });
        match found.as_slice() {
            [one] => service.add_holidays(&one.id, color).await,
            [] => Err(Problem::other(format!(
                "There are no holidays for {country}. See the list for how countries are written."
            ))),
            several => {
                let languages: Vec<String> =
                    several.iter().map(|one| one.language.clone()).collect();
                Err(Problem::other(format!(
                    "Which language? There is {}.",
                    crate::words::listed(&languages)
                )))
            }
        }
    }

    /// Changes the calendar with this name or ID.
    pub async fn edit_calendar(
        &self,
        calendar: &str,
        mut change: CalendarChange,
    ) -> Result<(), Problem> {
        let (account, calendar) = self.find_calendar(Some(calendar)).await?;
        let service = self.service(&account.id).await?;
        if let Some(color) = &change.color {
            change.color = Some(read_color(service.colors(), color)?.to_owned());
        }
        service.change_calendar(&calendar.id, &change).await
    }

    /// Adds the events of a file to a calendar.
    pub async fn import_file(
        &self,
        calendar: Option<&str>,
        path: &Path,
    ) -> Result<Imported, Problem> {
        let text = read_calendar_file(path)?;
        let (account, calendar) = self.find_calendar(calendar).await?;
        let service = self.service(&account.id).await?;
        let zone = self.settings().zone();
        service.import(&calendar.id, &text, zone).await
    }

    /// Writes a calendar as a new file in a folder. Gives its path, and how many
    /// events couldn't be read.
    pub async fn export_file(
        &self,
        calendar: &str,
        folder: &Path,
    ) -> Result<(std::path::PathBuf, usize), Problem> {
        let (account, calendar) = self.find_calendar(Some(calendar)).await?;
        let service = self.service(&account.id).await?;
        let zone = self.settings().zone();
        let (text, unreadable) = service.export(&calendar.id, zone).await?;
        let name = app_core::files::safe_name(&calendar.name, "ics", "Calendar");
        Ok((app_core::files::save_new(folder, &name, &text)?, unreadable))
    }
}
