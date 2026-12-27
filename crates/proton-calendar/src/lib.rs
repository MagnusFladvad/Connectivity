//! Proton Calendar: calendars, and events with their repeats.
//!
//! [`Calendars`] opens an account's calendars and keeps what it has read in
//! memory only, never on disk. What an event is made of follows Proton's web
//! app; each function names its source, and `docs/apis/proton.md` says what
//! was tested against the real service.

mod change;
mod error;
mod manage;
mod opened;
mod parts;
mod people;
mod store;
mod transfer;

pub use calendar_data::Role;
pub use error::CalendarError;
pub use manage::{
    CalendarDetails, CalendarInfo, Defaults, DefaultsChange, Holidays, Kind, NewCalendarDetails,
};
pub use proton_api::{CalendarEventId, CalendarId};
pub use store::{Calendars, Found};
pub use transfer::Imported;

/// The colors Proton lets calendars and events have, with names.
pub const COLORS: [(&str, &str); 20] = [
    ("Purple", "#8080FF"),
    ("Pink", "#DB60D6"),
    ("Strawberry", "#EC3E7C"),
    ("Carrot", "#F78400"),
    ("Sahara", "#936D58"),
    ("Enzian", "#5252CC"),
    ("Plum", "#A839A4"),
    ("Cerise", "#BA1E55"),
    ("Copper", "#C44800"),
    ("Soil", "#54473F"),
    ("Slate blue", "#415DF0"),
    ("Pacific", "#179FD9"),
    ("Reef", "#1DA583"),
    ("Fern", "#3CBB3A"),
    ("Olive", "#B4A40E"),
    ("Cobalt", "#273EB2"),
    ("Ocean", "#0A77A6"),
    ("Pine", "#0F735A"),
    ("Forest", "#258723"),
    ("Pickle", "#807304"),
];
