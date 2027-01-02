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

/// The page that no browser opened. [`crate::parts::Frame`] shows it.
pub(crate) static UNOPENED: GlobalSignal<Option<String>> = Signal::global(|| None);

impl Platform {
    /// Opens a page in the user's browser, where the app can. In a browser it
    /// can't: the user must follow a link ([`crate::parts::LinkButton`]).
    ///
    /// Returns whether the app can. If no browser opens then, the window says
    /// so and shows the link.
    #[must_use]
    pub fn open(self, url: &str) -> bool {
        if self != Self::Desktop {
            return false;
        }
        let url = url.to_owned();
        *UNOPENED.write() = None;
        dioxus::core::spawn_forever(async move {
            let asked = url.clone();
            let opened = tokio::task::spawn_blocking(move || crate::desktop::open(&asked)).await;
            if !opened.unwrap_or(false) {
                *UNOPENED.write() = Some(url);
            }
        });
        true
    }
}

/// Where this app is shown.
#[must_use]
pub fn use_platform() -> Platform {
    use_context()
}
