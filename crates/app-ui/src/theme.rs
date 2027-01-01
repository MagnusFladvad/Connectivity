//! The colours, sizes and shapes of every app.

/// The style sheet. It follows the desktop between light and dark.
pub const CSS: &str = include_str!("theme.css");

/// The look before, for the apps that have not moved yet.
pub(crate) const BEFORE: &str = include_str!("theme_before.css");
