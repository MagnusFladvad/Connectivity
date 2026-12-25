//! Calendar: the calendars of every account in one place.

mod acts;
mod backend;
pub mod described;
mod draft;
pub mod files;
mod hub;
pub mod input;
pub mod mcp;
mod notices;
mod place;
mod problem;
mod proton;
mod service;
mod settings;
#[cfg(test)]
mod testing;
pub mod ui;
pub mod words;

pub use acts::{is_repeating, read_calendar_file};
pub use backend::Backend;
pub use calendar_data::{Alert, Answer, By, Event, Moment, Person, Scope, Tz};
pub use draft::{Draft, Ending, Monthly, Repeats, Rhythm};
pub use hub::{Hub, Sent, Shown, Together};
pub use place::{Place, written, written_calendar};
pub use problem::Problem;
pub use proton::Proton;
pub use service::*;
pub use settings::{Settings, View};

/// The app's ID on the desktop.
pub const APP_ID: &str = "io.github.magnusfladvad.connectivity.calendar";

/// How desktops show Calendar.
pub const ENTRY: app_ui::package::Entry = app_ui::package::Entry {
    id: APP_ID,
    name: "Connectivity Calendar",
    comment: "Your calendars in every account",
    program: "connectivity-calendar",
    categories: "Office;Calendar;",
    keywords: "events;appointments;schedule;proton;calendar;",
    icon: include_str!("icon.svg"),
};
