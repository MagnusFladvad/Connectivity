//! How every app looks and runs.
//!
//! An app is a Dioxus component, and [`start::run`] is all of its `main`. What
//! every window does, such as following the accounts, is in [`window`], and the
//! settings that all apps share are in [`settings`]. [`web`] shows the same
//! component in a browser, which the page tests need. The parts in [`parts`] follow the sketches (docs/sketches) and WCAG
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
pub mod settings;
pub mod start;
pub mod theme;
pub mod web;
pub mod window;
pub mod words;

pub use platform::{Platform, use_platform};
pub use program::Program;
