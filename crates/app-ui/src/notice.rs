//! Notices on the desktop, beside what the app's window shows.

use std::collections::HashMap;

/// Shows a notice from an app, by its name and desktop ID. Without a desktop
/// this only logs why it couldn't.
pub async fn show(name: &str, id: &str, title: &str, text: &str) {
    if let Err(error) = send(name, id, title, text).await {
        tracing::warn!(%error, "can't show a notice");
    }
}

async fn send(name: &str, id: &str, title: &str, text: &str) -> zbus::Result<()> {
    let bus = zbus::Connection::session().await?;
    let actions: [&str; 0] = [];
    let hints: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
    bus.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            name,
            0u32,
            id,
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
