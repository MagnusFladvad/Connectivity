//! Words the window, the command line and the MCP server share.

use account_guard::{Event, EventKind, State};
use accounts_client::{AccountInfo, Service, Way, names};
pub use app_ui::words::{size, time};

use crate::services;

/// What signing in on the service's page means. Shown before every such
/// sign-in.
#[must_use]
pub fn full_access(service: Service) -> String {
    format!(
        "Signing in gives Connectivity full access to this {} account. {}",
        service.name(),
        services::access(service)
    )
}

/// What signing in with the password means. Shown before every such sign-in.
#[must_use]
pub fn password_access(service: Service) -> String {
    format!(
        "This gives Connectivity full access to the account, also to its settings. {} The \
         password is not saved, and it is forgotten when the sign-in ends.",
        services::password_use(service)
    )
}

/// After a sign-out that the service didn't confirm.
#[must_use]
pub fn session_left_open(service: Service) -> String {
    let service = service.name();
    format!(
        "The account is gone from this computer, but {service} did not confirm that the session \
         ended. You can end it on the {service} page."
    )
}

/// What stops an account, for the user to know beforehand.
pub const WHAT_PAUSES: &[&str] = &[
    "The service blocks calls, asks for a human check or restricts the account.",
    "The service asks for fewer calls several times in a row.",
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

/// The apps that an account could be signed in for and isn't; empty if there are
/// none.
#[must_use]
pub fn not_signed_in_for(account: &AccountInfo) -> String {
    let apps = account.service.apps(Way::Password);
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
