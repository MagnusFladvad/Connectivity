//! Fails when something new has no test. It only looks for the name of each
//! command, tool, operation and control in the tests; what the tests do with
//! it is for people to judge.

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
    include_str!("live_terminal.rs"),
    include_str!("live_window.rs"),
    include_str!("offline.rs"),
);

/// What no test uses, and why. `docs/testing.md` says so too.
const UNTESTED: &[(&str, &str)] = &[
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

fn untested(names: impl IntoIterator<Item = String>, uses: impl Fn(&str) -> bool) -> Vec<String> {
    let excused = |name: &str| UNTESTED.iter().any(|(one, _)| *one == name);
    let names = names.into_iter();
    names.filter(|name| !uses(name) && !excused(name)).collect()
}

fn in_quotes(name: &str) -> bool {
    TESTS.contains(&format!("\"{name}\""))
}

const NONE: Vec<String> = Vec::new();

#[tokio::test]
async fn every_tool_is_used() {
    let ask = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let answer = app_mcp::answer(&CalendarTools::default(), ask).await;
    let answer = answer.expect("answers");
    let tools = answer["result"]["tools"].as_array().expect("a list").iter();
    let names = tools.map(|tool| tool["name"].as_str().expect("a name").to_owned());
    assert_eq!(untested(names, in_quotes), NONE);
}

#[test]
fn every_command_is_used() {
    let program = env!("CARGO_BIN_EXE_connectivity-calendar");
    let help = std::process::Command::new(program).arg("--help").output();
    let help = String::from_utf8(help.expect("runs").stdout).expect("text");
    let (_, commands) = help.split_once("Commands:\n").expect("a list");
    let commands: Vec<String> = commands
        .lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.strip_prefix("  ")?.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(ToOwned::to_owned)
        .collect();
    assert!(commands.len() >= 20, "{commands:?}");
    assert_eq!(untested(commands, in_quotes), NONE);
}

#[test]
fn every_operation_is_used() {
    let service = include_str!("../src/service.rs");
    let (_, service) = service
        .split_once("pub trait CalendarService")
        .expect("the trait");
    let names: Vec<String> = service
        .split("fn ")
        .skip(1)
        .filter_map(|rest| Some(rest.split_once('(')?.0.to_owned()))
        .collect();
    assert!(names.len() > 20, "{names:?}");
    // By itself, or through the tool of the same name.
    let is_called = |name: &str| TESTS.contains(&format!(".{name}(")) || in_quotes(name);
    assert_eq!(untested(names, is_called), NONE);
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
    // One name for each `label:`, or two for `if … { "…" } else { "…" }`.
    let mut names: Vec<String> = Vec::new();
    for label in pages.split("label: ").skip(1) {
        let line = label.lines().next().unwrap_or_default();
        if let Some(rest) = line.strip_prefix('"') {
            names.extend(rest.split('"').next().map(ToOwned::to_owned));
        } else if line.starts_with("if ") {
            names.extend(line.split('"').skip(1).step_by(2).map(ToOwned::to_owned));
        }
    }
    names.sort();
    names.dedup();
    assert!(names.len() > 60, "{names:?}");
    // A name with something of the user's in it: the words before that.
    let is_used = |name: &str| match name.split_once('{') {
        // Some have what they are for after it, as "Edit {calendar}".
        None => {
            let with = |word: &str| TESTS.contains(&format!("\"{name} {word}{{"));
            in_quotes(name) || ["", "in ", "into "].into_iter().any(with)
        }
        Some(("", after)) => after
            .split_once('}')
            .is_some_and(|(_, end)| TESTS.contains(end)),
        Some((before, _)) => TESTS.contains(&format!("\"{before}")),
    };
    assert_eq!(untested(names, is_used), NONE);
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
