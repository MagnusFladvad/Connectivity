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
const UNTESTED: coverage::Excused = &[];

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
