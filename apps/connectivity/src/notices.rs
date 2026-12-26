//! Telling the user, through the desktop, that an account stopped.

use account_guard::{Event, EventKind};
use accounts_client::{App, names};

use crate::registry::Record;

/// What the user is told. `None` for events that need no attention.
#[must_use]
pub fn notice(name: &str, service: &str, event: &Event) -> Option<(String, String)> {
    let reason = event.reason.map(|r| r.text(service)).unwrap_or_default();
    match event.kind {
        EventKind::Paused => Some((
            format!("{name} is paused"),
            format!("{reason} No app uses it until you resume it in Connectivity."),
        )),
        EventKind::SignIn => Some((
            format!("Sign in to {name} again"),
            format!("{reason} Open Connectivity to sign in."),
        )),
        EventKind::Waiting | EventKind::Resumed | EventKind::SignedIn => None,
    }
}

/// What the user is told when one of an account's sessions ended, and others go
/// on. `account` has only those left.
#[must_use]
pub fn session_ended(account: &Record) -> (String, String) {
    let service = account.service;
    let (go_on, lost): (Vec<App>, Vec<App>) = App::USERS
        .iter()
        .filter(|&&app| service.way_for(app).is_some())
        .partition(|&&app| {
            account
                .ways
                .iter()
                .any(|&way| service.apps(way).any(|a| a == app))
        });
    (
        format!(
            "Sign in to {} again for {}",
            account.name,
            names(lost.into_iter())
        ),
        format!(
            "{} ended the session. Open Connectivity to sign in. For {}, nothing changes.",
            service.name(),
            names(go_on.into_iter())
        ),
    )
}

/// Shows a notice. Without a desktop this only logs why it couldn't.
pub async fn show(title: String, text: String) {
    app_ui::notice::show("Connectivity", crate::APP_ID, &title, &text).await;
}
