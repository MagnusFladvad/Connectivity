//! What calendars hold, whatever the service: events, how they repeat, their
//! alerts, and calendar files (iCalendar, RFC 5545).
//!
//! Nothing here calls a service or knows one. Dates are days as people see
//! them in a time zone; [`Moment`] is either a whole day or a time in a zone.

mod alert;
mod event;
mod file;
mod invite;
mod moment;
mod repeat;
mod series;
mod text;
mod zones;

pub use alert::{Alert, By};
pub use chrono_tz::{TZ_VARIANTS, Tz};
pub use event::{Answer, Event, Person, Role};
pub use file::{CalendarFile, Skipped, read_file, write_file};
pub use invite::{Letter, Told, concerns_people, is_at_other_times};
pub use moment::Moment;
pub use repeat::{Ends, Every, Repeat, WeekdayOf};
pub use series::{
    Occurrence, Scope, change_all, change_later, change_one, end_before, occurrences, same,
};
pub use text::{Component, Property, escaped, unescaped};
pub use zones::zone;

/// Why something can't be read or used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[must_use]
pub enum DataError {
    /// The text isn't a calendar file.
    #[error("it isn't a calendar file")]
    NotACalendar,
    /// Something a calendar entry needs is missing.
    #[error("it has no {0}")]
    Missing(&'static str),
    /// A value can't be understood.
    #[error("its {what} can't be read: {value}")]
    Bad {
        /// Which value.
        what: &'static str,
        /// What it says.
        value: String,
    },
    /// It ends before it starts.
    #[error("it ends before it starts")]
    EndsFirst,
}

impl DataError {
    pub(crate) fn bad(what: &'static str, value: &str) -> Self {
        Self::Bad {
            what,
            value: value.to_owned(),
        }
    }
}
