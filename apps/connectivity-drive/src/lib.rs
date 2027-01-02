//! Drive: the files of every account in one place.

mod behind;
pub mod choices;
pub mod described;
pub mod files;
pub mod handed;
mod hub;
mod keeper;
mod kept;
pub mod mcp;
mod mounted;
pub mod opened;
mod place;
pub mod preview;
mod problem;
mod proton;
mod readers;
pub mod rules;
mod search;
mod service;
mod services;
#[cfg(test)]
mod testing;
mod transfers;
pub mod ui;

pub use behind::Drive;
pub use choices::{Choices, Chosen, Column, Columns, Mount};
pub use handed::Handed;
pub use hub::{Hub, Together, View};
pub use keeper::{Keeper, rule_of};
pub use kept::{Filling, Kept};
pub use mounted::{MountState, Mounts, check_place};
pub use place::{Place, written};
pub use problem::Problem;
pub use proton::Proton;
pub use rules::{Rule, Rules, Spot};
pub use service::*;
pub use transfers::{IfTaken, Job, Status, Transfer, Transfers};

/// The app behind its window.
pub type Backend = app_core::Backend<Drive>;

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
