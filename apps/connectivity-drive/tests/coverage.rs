//! Fails when something new has no test. It only looks for the name of each
//! tool, operation and control in the tests; what the tests do with
//! it is for people to judge.

use app_testkit::coverage::{self, Excused};
use connectivity_drive::mcp::DriveTools;

/// Every test that uses the app.
const TESTS: &str = concat!(
    include_str!("common/mod.rs"),
    include_str!("live.rs"),
    include_str!("live_assistant.rs"),
    include_str!("live_invites.rs"),
    include_str!("live_pages.rs"),
    include_str!("live_window.rs"),
    include_str!("offline.rs"),
    include_str!("../src/ui/layout.rs"),
);

const RECEIVES: &str = "the receiver is a real account that the app must not look into";

/// What no test uses, and why. `docs/testing.md` says so too.
const UNTESTED: Excused = &[
    (
        "let_in",
        "it needs someone who makes an account after the invitation",
    ),
    (
        "Let in",
        "it needs someone who makes an account after the invitation",
    ),
    ("answer_invitation", RECEIVES),
    ("Accept", RECEIVES),
    ("Decline", RECEIVES),
    ("Leave", RECEIVES),
    ("Leave shared item", RECEIVES),
    (
        "Show more ({more} left)",
        "it needs more files than is fair to ask Proton to make",
    ),
    ("Go back", "it shows only when a page can't be read"),
];

const NONE: Vec<String> = Vec::new();

#[tokio::test]
async fn every_tool_is_used() {
    let names = coverage::tools(&DriveTools::default()).await;
    assert_eq!(coverage::untested_tools(names, TESTS, UNTESTED), NONE);
}

#[test]
fn every_operation_is_used() {
    let names = coverage::operations(include_str!("../src/service.rs"), "DriveService");
    assert!(names.len() > 35, "{names:?}");
    assert_eq!(coverage::untested_operations(names, TESTS, UNTESTED), NONE);
}

/// The pages with what a button says more to screen readers in its label, as it
/// is in the button's name.
fn with_about(pages: &str) -> String {
    let mut parts = pages.split("about: \"");
    let mut all = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        if let Some(label) = all.trim_end().strip_suffix("\",") {
            all = format!("{label} ");
        } else {
            all.push_str("about: \"");
        }
        all.push_str(part);
    }
    all
}

#[test]
fn every_control_is_used() {
    let pages = concat!(
        include_str!("../src/ui/accounts.rs"),
        include_str!("../src/ui/ask.rs"),
        include_str!("../src/ui/choosing.rs"),
        include_str!("../src/ui/detail.rs"),
        include_str!("../src/ui/dialogs.rs"),
        include_str!("../src/ui/hands.rs"),
        include_str!("../src/ui/head.rs"),
        include_str!("../src/ui/listing.rs"),
        include_str!("../src/ui/manage.rs"),
        include_str!("../src/ui/menu.rs"),
        include_str!("../src/ui/mod.rs"),
        include_str!("../src/ui/rows.rs"),
        include_str!("../src/ui/said.rs"),
        include_str!("../src/ui/settings.rs"),
        include_str!("../src/ui/share.rs"),
        include_str!("../src/ui/transfers.rs"),
        include_str!("../src/ui/upload.rs"),
    );
    let names = coverage::controls(&with_about(pages));
    assert!(names.len() > 60, "{names:?}");
    assert_eq!(coverage::untested_controls(names, TESTS, UNTESTED), NONE);
}

#[test]
fn every_exception_is_still_needed() {
    for (name, why) in UNTESTED {
        assert!(
            !TESTS.contains(&format!(".{name}(")),
            "{name} is tested ({why})"
        );
    }
}
