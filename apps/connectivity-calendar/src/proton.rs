//! Proton Calendar as a [`CalendarService`], and its errors as [`Problem`]s.

use std::sync::Arc;
use std::time::Duration;

use accounts_client::Typed;
use async_trait::async_trait;
use calendar_data::{Answer, Event, Moment, Scope, Tz};
use chrono::NaiveDate;
use proton_api::{ApiClient, ApiError};
use proton_auth::AccountKeys;
use proton_calendar as theirs;
use proton_calendar::{CalendarError, Calendars};

use crate::problem::sentence;
use crate::{
    Calendar, CalendarChange, CalendarId, CalendarService, Entry, EventId, Holidays, Imported,
    Kind, NewCalendar, Problem, Usual, UsualChange,
};

/// An account's calendars at Proton.
pub struct Proton {
    calendars: Calendars,
    /// The address that signed in, which the password belongs to.
    address: String,
}

impl Proton {
    /// For an account. Sends nothing yet.
    #[must_use]
    pub fn new(api: Arc<ApiClient>, keys: AccountKeys, address: String) -> Self {
        Self {
            calendars: Calendars::new(api, keys),
            address,
        }
    }
}

fn id(calendar: &CalendarId) -> theirs::CalendarId {
    theirs::CalendarId::new(&calendar.0)
}

fn event_id(event: &EventId) -> theirs::CalendarEventId {
    theirs::CalendarEventId::new(&event.0)
}

fn our_id(event: &theirs::CalendarEventId) -> EventId {
    EventId(event.as_str().to_owned())
}

fn entry(found: theirs::Found) -> Entry {
    Entry {
        calendar: CalendarId(found.calendar.as_str().to_owned()),
        id: our_id(&found.id),
        event: found.event,
        unreadable: found.unreadable,
        doubt: found.doubt,
        role: found.role,
    }
}

#[async_trait]
impl CalendarService for Proton {
    fn colors(&self) -> &'static [(&'static str, &'static str)] {
        &theirs::COLORS
    }

    fn addresses(&self) -> Vec<String> {
        self.calendars.addresses()
    }

    async fn calendars(&self) -> Result<Vec<Calendar>, Problem> {
        let listed = self.calendars.calendars().await?;
        let default = self.calendars.default_calendar().await?;
        let calendars = listed.into_iter().map(|one| Calendar {
            is_default: default.as_ref() == Some(&one.id),
            id: CalendarId(one.id.as_str().to_owned()),
            name: one.name,
            about: one.about,
            color: one.color,
            shown: one.shown,
            kind: match one.kind {
                theirs::Kind::Own => Kind::Own,
                theirs::Kind::Shared => Kind::Shared,
                theirs::Kind::Subscribed => Kind::Followed,
                theirs::Kind::Holidays => Kind::Holidays,
            },
            owner: one.owner,
            address: one.address,
            writable: one.writable,
            usable: one.active,
        });
        Ok(calendars.collect())
    }

    async fn events(
        &self,
        calendar: &CalendarId,
        first: NaiveDate,
        last: NaiveDate,
        zone: Tz,
    ) -> Result<Vec<Entry>, Problem> {
        let found = self
            .calendars
            .events(&id(calendar), first, last, zone)
            .await?;
        Ok(found.into_iter().map(entry).collect())
    }

    async fn everything(&self, calendar: &CalendarId) -> Result<Vec<Entry>, Problem> {
        let found = self.calendars.everything(&id(calendar)).await?;
        Ok(found.into_iter().map(entry).collect())
    }

    async fn event(&self, calendar: &CalendarId, event: &EventId) -> Result<Entry, Problem> {
        Ok(entry(
            self.calendars
                .event(&id(calendar), &event_id(event))
                .await?,
        ))
    }

    async fn refresh(&self) -> Result<bool, Problem> {
        Ok(self.calendars.refresh().await?)
    }

    async fn create(&self, calendar: &CalendarId, event: Event) -> Result<EventId, Problem> {
        Ok(our_id(&self.calendars.create(&id(calendar), event).await?))
    }

    async fn change(
        &self,
        calendar: &CalendarId,
        event: &EventId,
        shown: Moment,
        changed: Event,
        scope: Scope,
    ) -> Result<EventId, Problem> {
        let (calendar, event) = (id(calendar), event_id(event));
        let made = self
            .calendars
            .change(&calendar, &event, shown, changed, scope);
        Ok(our_id(&made.await?))
    }

    async fn delete(
        &self,
        calendar: &CalendarId,
        event: &EventId,
        shown: Moment,
        scope: Scope,
    ) -> Result<(), Problem> {
        let (calendar, event) = (id(calendar), event_id(event));
        Ok(self
            .calendars
            .delete(&calendar, &event, shown, scope)
            .await?)
    }

    async fn answer(
        &self,
        calendar: &CalendarId,
        event: &EventId,
        answer: Answer,
    ) -> Result<(), Problem> {
        let (calendar, event) = (id(calendar), event_id(event));
        Ok(self.calendars.answer(&calendar, &event, answer).await?)
    }

    async fn move_to(
        &self,
        calendar: &CalendarId,
        event: &EventId,
        to: &CalendarId,
    ) -> Result<EventId, Problem> {
        let (from, event, to) = (id(calendar), event_id(event), id(to));
        Ok(our_id(&self.calendars.move_to(&from, &event, &to).await?))
    }

    async fn create_calendar(&self, new: &NewCalendar) -> Result<CalendarId, Problem> {
        let new = new.clone();
        let details = theirs::NewCalendarDetails {
            name: new.name,
            about: new.about,
            color: new.color,
            address: new.address,
            link: new.link,
        };
        let made = self.calendars.create_calendar(&details).await?;
        Ok(CalendarId(made.as_str().to_owned()))
    }

    async fn change_calendar(
        &self,
        calendar: &CalendarId,
        change: &CalendarChange,
    ) -> Result<(), Problem> {
        let change = change.clone();
        let details = theirs::CalendarDetails {
            name: change.name,
            about: change.about,
            color: change.color,
            shown: change.shown,
        };
        Ok(self
            .calendars
            .change_calendar(&id(calendar), &details)
            .await?)
    }

    async fn needs_password(&self, calendar: &CalendarId) -> Result<bool, Problem> {
        Ok(self.calendars.needs_password(&id(calendar)).await?)
    }

    async fn delete_calendar(
        &self,
        calendar: &CalendarId,
        password: Option<Typed>,
    ) -> Result<(), Problem> {
        let id = id(calendar);
        let deleted = match password {
            Some(password) => {
                self.calendars
                    .delete_calendar_with_password(&id, &self.address, &password.0)
                    .await
            }
            None => self.calendars.delete_calendar(&id).await,
        };
        Ok(deleted?)
    }

    async fn set_default(&self, calendar: &CalendarId) -> Result<(), Problem> {
        Ok(self.calendars.set_default(&id(calendar)).await?)
    }

    async fn usual(&self, calendar: &CalendarId) -> Result<Usual, Problem> {
        Ok(usual(self.calendars.defaults(&id(calendar)).await?))
    }

    async fn usual_lately(&self, calendar: &CalendarId) -> Result<Usual, Problem> {
        let known = self
            .calendars
            .defaults_within(&id(calendar), LATELY)
            .await?;
        Ok(usual(known))
    }

    async fn set_usual(&self, calendar: &CalendarId, change: &UsualChange) -> Result<(), Problem> {
        let change = theirs::DefaultsChange {
            minutes: change.minutes,
            alerts: change.alerts.clone(),
            day_alerts: change.day_alerts.clone(),
        };
        Ok(self.calendars.set_defaults(&id(calendar), &change).await?)
    }

    async fn holidays(&self) -> Result<Vec<Holidays>, Problem> {
        let listed = self
            .calendars
            .holidays()
            .await?
            .into_iter()
            .map(|one| Holidays {
                id: CalendarId(one.id.as_str().to_owned()),
                country: one.country,
                language: one.language,
            });
        Ok(listed.collect())
    }

    async fn add_holidays(&self, calendar: &CalendarId, color: &str) -> Result<(), Problem> {
        Ok(self.calendars.add_holidays(&id(calendar), color).await?)
    }

    async fn import(
        &self,
        calendar: &CalendarId,
        file: &str,
        zone: Tz,
    ) -> Result<Imported, Problem> {
        let imported = self.calendars.import(&id(calendar), file, zone).await?;
        Ok(Imported {
            added: imported.added,
            without_people: imported.without_people,
            left_out: imported.left_out,
        })
    }

    async fn export(&self, calendar: &CalendarId, zone: Tz) -> Result<(String, usize), Problem> {
        Ok(self.calendars.export(&id(calendar), zone).await?)
    }
}

/// How old the usual alerts may be when alerts are looked for.
const LATELY: Duration = Duration::from_mins(5);

fn usual(defaults: theirs::Defaults) -> Usual {
    Usual {
        minutes: defaults.minutes,
        alerts: defaults.alerts,
        day_alerts: defaults.day_alerts,
    }
}

impl From<CalendarError> for Problem {
    fn from(error: CalendarError) -> Self {
        match error {
            CalendarError::Api(error) => error.into(),
            CalendarError::Data(error) => error.into(),
            CalendarError::NoCalendar => Self::CalendarGone,
            CalendarError::NoEvent => Self::EventGone,
            CalendarError::ReadOnly => Self::ReadOnly,
            CalendarError::NobodyInvited(reason) => Self::Other(format!(
                "The event is saved, but nobody was invited. Add the people again. {}",
                Self::from(*reason)
            )),
            CalendarError::ToldOnly(reason) => Self::Other(format!(
                "The emails are sent, but the event was not saved. Look at it and try again. {}",
                Self::from(*reason)
            )),
            CalendarError::Changed => Self::Changed,
            CalendarError::Partly { done, all, reason } => Self::Other(format!(
                "{done} of {all} changes were made. Then: {}",
                Self::from(*reason)
            )),
            CalendarError::MovedPartly(reason) => Self::Other(format!(
                "Only a part of the event was copied to the new calendar. \
                 The first one is still there as it was. {}",
                Self::from(*reason)
            )),
            CalendarError::StillThere(reason) => Self::Other(format!(
                "The event is in the new calendar, but the first one is still there. {}",
                Self::from(*reason)
            )),
            other => Self::Other(sentence(&other)),
        }
    }
}

impl From<ApiError> for Problem {
    fn from(error: ApiError) -> Self {
        match error {
            _ if error.is_offline() => Self::Offline("Proton"),
            ApiError::Stopped(refusal) => Self::Account(refusal.to_string()),
            ApiError::LoginRequired => Self::Account(sentence(&error)),
            // The time after the password ended meanwhile (docs/apis/proton.md).
            _ if error.needs_password() => Self::Other(
                "Proton wants your password for this. Try again, and Calendar asks for it."
                    .to_owned(),
            ),
            _ if error.is_wrong_password() => {
                Self::Other("That password is not right. Nothing was changed.".to_owned())
            }
            _ if error.is_human_check() => Self::Account(
                "Proton wants to check that you are a person. Sign in to this account again in \
                 Connectivity, where Proton asks you."
                    .to_owned(),
            ),
            ApiError::Api { message, .. } => Self::Other(format!("Proton said: {message}")),
            other => Self::Other(other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_password_is_explained() {
        let refused = ApiError::Api {
            status: 403,
            code: 9101,
            message: "x".to_owned(),
            details: None,
        };
        let problem = Problem::from(refused).to_string();
        assert!(problem.contains("your password"), "{problem}");
    }

    #[test]
    fn what_proton_says_to_a_password_is_plain() {
        let refused = |code| {
            let error = ApiError::Api {
                status: 422,
                code,
                message: "x".to_owned(),
                details: None,
            };
            Problem::from(CalendarError::from(proton_auth::AuthError::from(error)))
        };
        let wrong = refused(8002).to_string();
        assert!(wrong.contains("password is not right"), "{wrong}");
        let check = refused(9001).to_string();
        assert!(check.contains("that you are a person"), "{check}");
    }

    #[test]
    fn a_move_that_stops_says_what_is_where() {
        let offline = || Box::new(CalendarError::Api(ApiError::Timeout));
        let partly = Problem::from(CalendarError::MovedPartly(offline())).to_string();
        assert!(
            partly.contains("still there as it was. Can't reach"),
            "{partly}"
        );
        let twice = Problem::from(CalendarError::StillThere(offline())).to_string();
        assert!(twice.contains("still there. Can't reach"), "{twice}");
    }
}
