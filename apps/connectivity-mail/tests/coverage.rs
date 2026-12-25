//! Fails when something new has no command or no tool. The command line runs
//! the tools, so a tool that no command names can't be reached from there.

use connectivity_mail::mcp::MailTools;

use app_mcp::Tools;

const COMMANDS: &str = include_str!("../src/command_line.rs");
const TOOLS: &str = include_str!("../src/mcp.rs");

/// The operations that tools reach by another way, and which.
const ELSEWHERE: &[(&str, &str)] = &[
    ("list", "Hub::list, for several accounts and pages"),
    ("newsletters", "Hub::newsletters, for all accounts"),
    ("changed", "Hub::changed, which the window asks"),
    (
        "picture",
        "desk::remote_pictures, which only the pages need",
    ),
    ("save_draft", "every tool that writes a draft"),
    ("web_page", "the listings"),
];

#[test]
fn every_tool_has_a_command() {
    let without: Vec<String> = MailTools::default()
        .list()
        .iter()
        .map(|tool| tool.name().to_owned())
        .filter(|name| !COMMANDS.contains(&format!("\"{name}\"")))
        .collect();
    assert_eq!(without, Vec::<String>::new());
}

#[test]
fn every_operation_has_a_tool() {
    let service = include_str!("../src/service.rs");
    let (_, service) = service
        .split_once("pub trait MailService")
        .expect("the trait");
    let names: Vec<&str> = service
        .split("fn ")
        .skip(1)
        .filter_map(|rest| Some(rest.split_once('(')?.0))
        .collect();
    assert!(names.len() > 40, "{names:?}");
    let without: Vec<&&str> = names
        .iter()
        .filter(|name| !TOOLS.contains(&format!(".{name}(")))
        .filter(|name| !ELSEWHERE.iter().any(|(one, _)| one == *name))
        .collect();
    assert_eq!(without, Vec::<&&str>::new());
}
