//! Fails when a new tool or control has no test.

use app_testkit::coverage;
use connectivity::mcp::AccountTools;

/// Every test that uses the app.
const TESTS: &str = concat!(
    include_str!("assistant.rs"),
    include_str!("live.rs"),
    include_str!("pages.rs"),
    include_str!("service.rs"),
    include_str!("window.rs"),
);

/// What no test uses, and why.
const UNTESTED: coverage::Excused = &[
    ("Add an account", "no test yet"),
    ("Add another account", "no test yet"),
    ("Change", "no test yet"),
    ("Choose apps", "no test yet"),
    ("Close", "no test yet"),
    ("Code", "no test account asks for a code"),
    ("Continue", "no test yet"),
    ("Display name", "no test yet"),
    ("I have done it", "no test yet"),
    ("Keep paused", "no test yet"),
    ("Move down", "no test yet"),
    ("Move up", "no test yet"),
    ("Open", "no test yet"),
    ("Open the page again", "no test yet"),
    ("Open the {name} page", "no test yet"),
    ("Remove", "no test yet"),
    ("Save", "no test yet"),
    ("Second password", "no test account has one"),
    ("Show details", "no test yet"),
    ("Signed in", "a line of text, not a control"),
    ("Storage", "no test yet"),
    ("Storage used", "no test yet"),
    ("Version", "a line of text, not a control"),
];

#[tokio::test]
async fn every_tool_is_used() {
    let names = coverage::tools(&AccountTools).await;
    let left = coverage::untested_tools(names, TESTS, UNTESTED);
    assert_eq!(left, Vec::<String>::new());
}

#[test]
fn every_control_is_used() {
    let pages = concat!(
        include_str!("../src/ui/account.rs"),
        include_str!("../src/ui/home.rs"),
        include_str!("../src/ui/import.rs"),
        include_str!("../src/ui/mod.rs"),
        include_str!("../src/ui/password.rs"),
        include_str!("../src/ui/questions.rs"),
        include_str!("../src/ui/settings.rs"),
        include_str!("../src/ui/sign_in.rs"),
    );
    let names = coverage::controls(pages);
    let left = coverage::untested_controls(names, TESTS, UNTESTED);
    assert_eq!(left, Vec::<String>::new());
}
