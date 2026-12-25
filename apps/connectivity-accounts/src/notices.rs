//! Telling the user, through the desktop, that an account stopped.

use account_guard::{Event, EventKind};

/// What the user is told. `None` for events that need no attention.
#[must_use]
pub fn notice(name: &str, service: &str, event: &Event) -> Option<(String, String)> {
    let reason = event.reason.map(|r| r.text(service)).unwrap_or_default();
    match event.kind {
        EventKind::Paused => Some((
            format!("{name} is paused"),
            format!("{reason} No app uses it until you resume it in Accounts."),
        )),
        EventKind::SignIn => Some((
            format!("Sign in to {name} again"),
            format!("{reason} Open Accounts to sign in."),
        )),
        EventKind::Waiting | EventKind::Resumed | EventKind::SignedIn => None,
    }
}

/// Shows a notice.
pub async fn show(title: String, text: String) {
    app_ui::notice::show("Connectivity Accounts", crate::APP_ID, &title, &text).await;
}
