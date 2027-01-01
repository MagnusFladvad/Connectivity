//! Drive: the files of every account in one place.

mod backend;
pub mod described;
pub mod files;
pub mod handed;
mod hub;
pub mod mcp;
pub mod opened;
mod place;
pub mod preview;
mod problem;
mod proton;
mod readers;
mod search;
mod service;
mod services;
#[cfg(test)]
mod testing;
mod transfers;
pub mod ui;
pub mod web;

pub use backend::{Backend, Ready};
pub use hub::{Hub, Together, View};
pub use place::{Place, written};
pub use problem::Problem;
pub use proton::Proton;
pub use service::*;
pub use transfers::{IfTaken, Job, Status, Transfer, Transfers};

/// The app's ID on the desktop.
pub const APP_ID: &str = "io.github.magnusfladvad.connectivity.drive";

/// How desktops show Drive.
pub const ENTRY: app_ui::package::Entry = app_ui::package::Entry {
    id: APP_ID,
    name: "Connectivity Drive",
    comment: "Your files in every account",
    program: "connectivity-drive",
    categories: "Network;FileTransfer;",
    keywords: "files;cloud;storage;proton;drive;",
    icon: include_str!("icon.svg"),
};
