//! Calendar: the calendars of every account in one place.

mod acts;
pub mod described;
mod draft;
mod hub;
pub mod input;
pub mod mcp;
mod notices;
mod place;
mod problem;
mod proton;
mod service;
mod services;
mod settings;
#[cfg(test)]
mod testing;
pub mod ui;
pub mod words;

pub use acts::{is_repeating, read_calendar_file};
/// The app behind its window.
pub type Backend = app_core::Backend<Hub>;
pub use calendar_data::{Alert, Answer, By, Event, Moment, Person, Role, Scope, Told, Tz};
pub use draft::{Draft, Ending, Monthly, Repeats, Rhythm};
pub use hub::{Hub, Sent, Shown, Together};
pub use place::{Place, written, written_calendar};
pub use problem::Problem;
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
    keywords: "events;appointments;schedule;calendar;",
    icon: include_str!("icon.svg"),
};

/// The app's folder for what it stores. Nothing from the calendars is ever in
/// it.
#[must_use]
pub fn data_folder() -> std::path::PathBuf {
    app_core::files::data_folder("calendar")
}
