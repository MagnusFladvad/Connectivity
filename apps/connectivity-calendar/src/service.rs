//! What the app needs from a service. Each service has its own implementation;
//! the app knows only this.

use accounts_client::Typed;
use async_trait::async_trait;
use calendar_data::{Alert, Answer, Event, Moment, Role, Scope, Tz};
use chrono::NaiveDate;

use crate::Problem;

/// A calendar's ID at its service.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CalendarId(pub String);

/// An event's ID in its calendar. All its repeats share it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventId(pub String);

/// What kind of calendar it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The user's own.
    Own,
    /// Someone else shares it.
    Shared,
    /// Followed from a link.
    Followed,
    /// Public holidays.
    Holidays,
}

/// A calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
pub struct Calendar {
    /// Its ID.
    pub id: CalendarId,
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// Its color, such as `#8080FF`.
    pub color: String,
    /// Whether the user wants to see it.
    pub shown: bool,
    /// What kind it is.
    pub kind: Kind,
    /// Whose it is, for a shared one.
    pub owner: Option<String>,
    /// The address of the account that has it.
    pub address: String,
    /// Whether its events can be changed.
    pub writable: bool,
    /// Whether it can be opened at all.
    pub usable: bool,
    /// Whether new events of the account go there.
    pub is_default: bool,
}

impl Calendar {
    /// Whether new events can go there.
    #[must_use]
    pub const fn takes_events(&self) -> bool {
        self.writable && self.usable
    }
}

/// An event in a calendar, or one of its repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its calendar.
    pub calendar: CalendarId,
    /// Its ID.
    pub id: EventId,
    /// The event, with the start and end of this repeat.
    pub event: Event,
    /// Why some of it can't be read.
    pub unreadable: Option<String>,
    /// Why it may not be from whom it says.
    pub doubt: Option<String>,
    /// Who the user is in it.
    pub role: Role,
}

/// What is usual for a calendar's events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usual {
    /// How long a new event is, in minutes.
    pub minutes: u32,
    /// Alerts for events with a time.
    pub alerts: Vec<Alert>,
    /// Alerts for events of whole days.
    pub day_alerts: Vec<Alert>,
}

/// A change of what is usual. What is `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsualChange {
    /// How long a new event is, in minutes.
    pub minutes: Option<u32>,
    /// Alerts for events with a time.
    pub alerts: Option<Vec<Alert>>,
    /// Alerts for events of whole days.
    pub day_alerts: Option<Vec<Alert>>,
}

/// A calendar to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCalendar {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// Its color, one of [`CalendarService::colors`].
    pub color: String,
    /// The account's address that has it. `None` for the first.
    pub address: Option<String>,
    /// A link to a calendar file to follow.
    pub link: Option<String>,
}

/// What to change about a calendar. What is `None` stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarChange {
    /// Its name.
    pub name: Option<String>,
    /// What it is for.
    pub about: Option<String>,
    /// Its color.
    pub color: Option<String>,
    /// Whether the user wants to see it.
    pub shown: Option<bool>,
}

/// A calendar of public holidays that can be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holidays {
    /// Its ID.
    pub id: CalendarId,
    /// The country, in its own words.
    pub country: String,
    /// The language, in its own words.
    pub language: String,
}

/// What became of an imported file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// How many events were added or brought up to date.
    pub added: usize,
    /// How many of them lost their people: nobody is told about an import.
    pub without_people: usize,
    /// The events that weren't, by title, and why.
    pub left_out: Vec<(String, String)>,
}

/// An account's calendars at a service.
#[async_trait]
pub trait CalendarService: Send + Sync {
    /// The colors that calendars and events can have, as name and value.
    fn colors(&self) -> &'static [(&'static str, &'static str)];
    /// The addresses of the account that can have calendars.
    fn addresses(&self) -> Vec<String>;

    /// The calendars, in the user's order.
    async fn calendars(&self) -> Result<Vec<Calendar>, Problem>;
    /// What takes place in a calendar from one day to another, as seen in a
    /// time zone.
    async fn events(
        &self,
        calendar: &CalendarId,
        first: NaiveDate,
        last: NaiveDate,
        zone: Tz,
    ) -> Result<Vec<Entry>, Problem>;
    /// Every event of a calendar, each once, however often it repeats.
    async fn everything(&self, calendar: &CalendarId) -> Result<Vec<Entry>, Problem>;
    /// One event, read again, at its first start.
    async fn event(&self, calendar: &CalendarId, id: &EventId) -> Result<Entry, Problem>;
    /// Asks what changed since the last look. Whether anything did.
    async fn refresh(&self) -> Result<bool, Problem>;

    /// Adds an event, and invites its people by email.
    async fn create(&self, calendar: &CalendarId, event: Event) -> Result<EventId, Problem>;
    /// Changes an event, or some of its repeats. `shown` is the start of the
    /// repeat the user changed, as they saw it. People who are added, for whom
    /// something changes, or who are left out, are told by email.
    async fn change(
        &self,
        calendar: &CalendarId,
        id: &EventId,
        shown: Moment,
        changed: Event,
        scope: Scope,
    ) -> Result<EventId, Problem>;
    /// Deletes an event, or some of its repeats, and tells its people by email.
    /// An invitation goes as a whole.
    async fn delete(
        &self,
        calendar: &CalendarId,
        id: &EventId,
        shown: Moment,
        scope: Scope,
    ) -> Result<(), Problem>;
    /// Answers an invitation, and tells who invited by email.
    async fn answer(
        &self,
        calendar: &CalendarId,
        id: &EventId,
        answer: Answer,
    ) -> Result<(), Problem>;
    /// Moves an event with all its repeats to another calendar of the account.
    async fn move_to(
        &self,
        calendar: &CalendarId,
        id: &EventId,
        to: &CalendarId,
    ) -> Result<EventId, Problem>;

    /// Makes a calendar, or follows a link.
    async fn create_calendar(&self, new: &NewCalendar) -> Result<CalendarId, Problem>;
    /// Changes a calendar's name, color and so on.
    async fn change_calendar(
        &self,
        calendar: &CalendarId,
        change: &CalendarChange,
    ) -> Result<(), Problem>;
    /// Whether the service wants the password before it deletes this calendar.
    async fn needs_password(&self, calendar: &CalendarId) -> Result<bool, Problem>;
    /// Deletes a calendar with its events, or stops following it. The password
    /// is for a service that [needs](Self::needs_password) it, and is not kept.
    async fn delete_calendar(
        &self,
        calendar: &CalendarId,
        password: Option<Typed>,
    ) -> Result<(), Problem>;
    /// Sends new events of the account there.
    async fn set_default(&self, calendar: &CalendarId) -> Result<(), Problem>;
    /// What is usual for a calendar's events, as it is now.
    async fn usual(&self, calendar: &CalendarId) -> Result<Usual, Problem>;
    /// The same, for looking often: it may be some minutes old.
    async fn usual_lately(&self, calendar: &CalendarId) -> Result<Usual, Problem>;
    /// Changes what is usual.
    async fn set_usual(&self, calendar: &CalendarId, change: &UsualChange) -> Result<(), Problem>;
    /// The calendars of public holidays that can be added.
    async fn holidays(&self) -> Result<Vec<Holidays>, Problem>;
    /// Adds a calendar of public holidays.
    async fn add_holidays(&self, id: &CalendarId, color: &str) -> Result<(), Problem>;

    /// Adds the events of a calendar file. A time without a zone is in `zone`.
    async fn import(
        &self,
        calendar: &CalendarId,
        file: &str,
        zone: Tz,
    ) -> Result<Imported, Problem>;
    /// A calendar as a file, and how many of its events aren't in it because
    /// they can't be read.
    async fn export(&self, calendar: &CalendarId, zone: Tz) -> Result<(String, usize), Problem>;
}
