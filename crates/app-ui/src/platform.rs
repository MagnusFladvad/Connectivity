//! What differs between a window and a browser tab.

use dioxus::prelude::*;

/// Where the app is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// In a window on the user's desktop.
    Desktop,
    /// In a browser, maybe on another device than the one the app runs on.
    Web,
}

impl Platform {
    /// Opens a page in the user's browser, where the app can. In a browser it
    /// can't: the user must follow a link ([`crate::parts::LinkButton`]).
    #[must_use]
    pub fn open(self, url: &str) -> bool {
        self == Self::Desktop && crate::desktop::open(url)
    }
}

/// Where this app is shown.
#[must_use]
pub fn use_platform() -> Platform {
    use_context()
}
