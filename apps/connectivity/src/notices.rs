//! Telling the user, through the desktop, that an account stopped.

use std::collections::HashMap;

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
    if let Err(error) = send(&title, &text).await {
        tracing::warn!(%error, "can't show a notice");
    }
}

async fn send(title: &str, text: &str) -> zbus::Result<()> {
    let bus = zbus::Connection::session().await?;
    let actions: [&str; 0] = [];
    let hints: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
    bus.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            "Connectivity",
            0u32,
            crate::APP_ID,
            title,
            text,
            actions.as_slice(),
            hints,
            -1i32,
        ),
    )
    .await?;
    Ok(())
}
