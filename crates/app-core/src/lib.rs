//! What every app does with the accounts, whatever its things are. It has no
//! windows: those are in `app-ui`.
//!
//! - [`Hub`] opens each account once and asks all of them together. An app says
//!   how an account is opened at its service ([`Open`]), and its own hub is made
//!   around this one.
//! - [`Behind`] is what the shared window needs of an app's hub.
//! - [`Problem`] is what can go wrong in every app, in words for the user. An
//!   app's own errors are made around it.
//! - [`files`] keeps what the app stores private, and [`settings`] the user's
//!   choices.
//!
//! How an app uses them is in Calendar: `hub.rs`, `problem.rs`, `services.rs`.

mod behind;
pub mod described;
pub mod files;
mod hub;
mod problem;
mod proton;
pub mod settings;

pub use behind::{Backend, Behind};
pub use hub::{Hub, Open, Together, find_account};
pub use problem::{Problem, sentence};
