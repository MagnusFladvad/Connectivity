//! Words the window, the command line and the MCP server share.

use account_guard::{Event, EventKind, State};
use accounts_client::{AccountInfo, App, Service, names};
pub use app_ui::words::{size, time};

/// What signing in on the Proton page means. Shown before every such sign-in.
pub const FULL_ACCESS: &str = "Signing in gives Connectivity full access to this Proton account. \
    Proton has no smaller access for apps like these.";

/// What signing in with the password means. Shown before every such sign-in.
pub const PASSWORD_ACCESS: &str = "This gives Connectivity full access to the account, also to \
    its settings. Proton gets a proof of your password, not the password itself. The password is \
    not saved, and it is forgotten when the sign-in ends.";

/// After a sign-out that Proton didn't confirm.
pub const SESSION_LEFT_OPEN: &str = "The account is gone from this computer, but Proton did not \
    confirm that the session ended. You can end it on Proton's page, under Security.";

/// What stops an account, for the user to know beforehand.
pub const WHAT_PAUSES: &[&str] = &[
    "Proton blocks calls, asks for a human check or restricts the account.",
    "Proton asks for fewer calls several times in a row.",
    "Several refusals in a row that Connectivity does not know.",
];

/// An account's state in a few words.
#[must_use]
pub fn state(service: Service, state: State) -> String {
    match state {
        State::Active => "Signed in".to_owned(),
        State::SignIn => "Sign in again".to_owned(),
        State::Paused { reason, since } => {
            format!(
                "Paused since {}. {}",
                time(since),
                reason.text(service.name())
            )
        }
    }
}

/// The apps that an account isn't signed in for; empty if there are none.
#[must_use]
pub fn not_signed_in_for(account: &AccountInfo) -> String {
    let apps = App::USERS.iter().copied();
    names(apps.filter(|&app| !account.is_signed_in_for(app)))
}

/// What happened, without the time.
#[must_use]
pub fn event_title(kind: EventKind) -> &'static str {
    match kind {
        EventKind::Waiting => "Waited",
        EventKind::Paused => "Paused",
        EventKind::SignIn => "Signed out by the service",
        EventKind::Resumed => "Resumed",
        EventKind::SignedIn => "Signed in again",
    }
}

/// An event as one line, with the details support would ask for. It never holds
/// an address, a file name or a token.
#[must_use]
pub fn event(service: Service, event: &Event) -> String {
    let mut line = format!("{}  {}", time(event.time), event_title(event.kind));
    if let Some(reason) = event.reason {
        line += ". ";
        line += &reason.text(service.name());
    }
    let details = event_details(event);
    if !details.is_empty() {
        line.push_str(" (");
        line.push_str(&details);
        line.push(')');
    }
    line
}

/// The call and the codes of an event.
#[must_use]
pub fn event_details(event: &Event) -> String {
    let mut details = Vec::new();
    if let Some(call) = &event.call {
        details.push(call.clone());
    }
    if let Some(status) = event.status {
        details.push(format!("HTTP {status}"));
    }
    if let Some(code) = event.code {
        details.push(format!("code {code}"));
    }
    details.join(", ")
}

#[cfg(test)]
mod tests {
    use account_guard::Reason;

    use super::*;

    #[test]
    fn an_event_says_what_support_would_ask() {
        let line = event(
            Service::Proton,
            &Event {
                time: 1_760_000_000,
                kind: EventKind::Paused,
                reason: Some(Reason::HumanCheck),
                call: Some("core/v4/users".to_owned()),
                status: Some(422),
                code: Some(9001),
            },
        );
        assert!(line.contains("Paused. Proton wants to check that you are a person."));
        assert!(line.ends_with("(core/v4/users, HTTP 422, code 9001)"));
    }
}
