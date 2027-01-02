//! Fails when something new has no test (`app_testkit::coverage`).

use app_testkit::coverage::{
    Excused, controls, operations, tools, untested_controls, untested_operations, untested_tools,
};
use connectivity_calendar::mcp::CalendarTools;

/// Every test that uses the app.
const TESTS: &str = concat!(
    include_str!("common/mod.rs"),
    include_str!("live.rs"),
    include_str!("live_assistant.rs"),
    include_str!("live_delete.rs"),
    include_str!("live_holidays.rs"),
    include_str!("live_pages.rs"),
    include_str!("live_people.rs"),
    include_str!("live_window.rs"),
    include_str!("offline.rs"),
);

/// What no test uses, and why. `docs/testing.md` says so too.
const UNTESTED: Excused = &[
    (
        "export",
        "its tool is `export_calendar`, which the tests use",
    ),
    (
        "Invitation address",
        "it is only there for an account with several addresses",
    ),
    (
        "Account",
        "it is only there when several accounts have no calendar; the layout test uses it",
    ),
    ("Importing…", "it shows only for a moment"),
    ("Deleting…", "it shows only for a moment"),
    ("Saving…", "it shows only for a moment"),
];

const NONE: Vec<String> = Vec::new();

#[tokio::test]
async fn every_tool_is_used() {
    let names = tools(&CalendarTools::default()).await;
    assert_eq!(untested_tools(names, TESTS, UNTESTED), NONE);
}

#[test]
fn every_operation_is_used() {
    let names = operations(include_str!("../src/service.rs"), "CalendarService");
    assert!(names.len() > 20, "{names:?}");
    assert_eq!(untested_operations(names, TESTS, UNTESTED), NONE);
}

#[test]
fn every_control_is_used() {
    let pages = concat!(
        include_str!("../src/ui/detail.rs"),
        include_str!("../src/ui/dialogs.rs"),
        include_str!("../src/ui/edit.rs"),
        include_str!("../src/ui/manage.rs"),
        include_str!("../src/ui/mod.rs"),
    );
    let names = controls(pages);
    assert!(names.len() > 60, "{names:?}");
    assert_eq!(untested_controls(names, TESTS, UNTESTED), NONE);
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
