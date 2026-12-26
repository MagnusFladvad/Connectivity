//! Mail: the mail of every account in one place.

mod backend;
pub mod described;
pub mod desk;
pub mod html;
mod hub;
pub mod letter;
pub mod mcp;
mod problem;
mod proton;
mod service;
pub mod services;
#[cfg(test)]
mod testing;
pub mod ui;
pub mod web;

pub use backend::{Backend, Ready};
pub use hub::{Hub, Mails, Together, written};
pub use problem::Problem;
pub use proton::Proton;
pub use service::*;

/// The app's ID on the desktop.
pub const APP_ID: &str = "io.github.magnusfladvad.connectivity.mail";

/// The app's folder for what it stores.
#[must_use]
pub fn data_folder() -> std::path::PathBuf {
    app_ui::files::data_folder("mail")
}

/// How desktops show Mail.
pub const ENTRY: app_ui::package::Entry = app_ui::package::Entry {
    id: APP_ID,
    name: "Connectivity Mail",
    comment: "Your mail in every account",
    program: "connectivity-mail",
    categories: "Network;Email;",
    keywords: "email;mail;inbox;",
    icon: include_str!("icon.svg"),
};
