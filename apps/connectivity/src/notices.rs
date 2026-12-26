//! Telling the user, through the desktop, that an account stopped.

use account_guard::{Event, EventKind};
use accounts_client::{App, names};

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

/// What the user is told when the session with the password ended, and Drive's
/// own goes on.
#[must_use]
pub fn session_ended(name: &str) -> (String, String) {
    let apps = names(App::USERS.iter().copied().filter(|&app| app != App::Drive));
    (
        format!("Sign in to {name} again for {apps}"),
        "Proton ended the session. Open Connectivity to sign in. Drive goes on.".to_owned(),
    )
}

/// Shows a notice. Without a desktop this only logs why it couldn't.
pub async fn show(title: String, text: String) {
    app_ui::notice::show("Connectivity", crate::APP_ID, &title, &text).await;
}
