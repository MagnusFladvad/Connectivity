//! How every app looks and runs.
//!
//! An app is a Dioxus component. [`desktop::run`] shows it in a window and
//! [`web::serve`] shows the same component in a browser, so an app is written
//! once. The parts in [`parts`] follow the sketches (docs/sketches) and WCAG
//! 2.2 level AA: use them instead of plain elements, and the names, focus,
//! contrast and target sizes are right.

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]

pub mod desktop;
pub mod look;
pub mod notice;
pub mod package;
pub mod parts;
mod platform;
mod program;
pub mod theme;
pub mod web;
pub mod words;

pub use platform::{Platform, use_platform};
pub use program::Program;
