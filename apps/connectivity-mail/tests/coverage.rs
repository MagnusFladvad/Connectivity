//! Fails when something new has no command, no tool or no test. The command
//! line runs the tools, so a tool that no command names can't be reached from
//! there. For tests it only looks for the name of each command, tool, operation
//! and control; what the tests do with it is for people to judge.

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

/// Every test that uses the app.
const TESTS: &str = concat!(
    include_str!("common/mod.rs"),
    include_str!("live.rs"),
    include_str!("live_assistant.rs"),
    include_str!("live_pages.rs"),
    include_str!("live_terminal.rs"),
    include_str!("live_window.rs"),
    include_str!("offline.rs"),
);

const REPORTS: &str = "it would tell Proton something false";
const NEWSLETTER: &str = "it needs a newsletter, which someone must have subscribed to";
const PAID: &str = "it needs a paid plan";
const MOMENT: &str = "it shows only for a moment";
const THERE: &str = "it opens or copies something on the user's computer";

/// What no test uses, and why. `docs/testing.md` says so too.
const UNTESTED: &[(&str, &str)] = &[
    ("mark_safe", REPORTS),
    ("mark-safe", REPORTS),
    ("report_phishing", REPORTS),
    ("change_newsletter", NEWSLETTER),
    ("sort_newsletter", NEWSLETTER),
    ("sort-newsletter", NEWSLETTER),
    ("unsubscribe_newsletter", NEWSLETTER),
    ("unsubscribe-newsletter", NEWSLETTER),
    ("forget_newsletter", NEWSLETTER),
    ("forget-newsletter", NEWSLETTER),
    ("Archive all", NEWSLETTER),
    ("Do the same for future messages", NEWSLETTER),
    ("Handle messages already received", NEWSLETTER),
    ("I have unsubscribed", NEWSLETTER),
    ("Mark all as read", NEWSLETTER),
    ("Move to folder", NEWSLETTER),
    ("Not a newsletter", NEWSLETTER),
    ("Open the page", NEWSLETTER),
    ("See its messages", NEWSLETTER),
    ("Trash all", NEWSLETTER),
    ("Unsubscribe", NEWSLETTER),
    ("Unsubscribe in the browser", NEWSLETTER),
    ("Answer in the browser", "it needs an invitation"),
    ("Back to the inbox now", PAID),
    ("Keep it instead", PAID),
    (
        "Send receipt",
        "nobody asks for one in their own mail, and the tests write to no one else",
    ),
    ("Adding…", MOMENT),
    ("Loading…", MOMENT),
    ("Copy", THERE),
    ("Edit", "the test finds it by its hint"),
    ("Send without file", "it is the button \"Send\" once more"),
    (
        "Settings for this account only",
        "it needs a second account",
    ),
    (
        "Show more",
        "it needs more mails than is fair to ask Proton to send",
    ),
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

#[test]
fn every_tool_is_used() {
    let tools = MailTools::default().list();
    let names = tools.iter().map(|tool| tool.name().to_owned());
    assert_eq!(untested(names, in_quotes), NONE);
}

#[test]
fn every_command_is_used() {
    let program = env!("CARGO_BIN_EXE_connectivity-mail");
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
    assert!(commands.len() >= 50, "{commands:?}");
    assert_eq!(untested(commands, in_quotes), NONE);
}

#[test]
fn every_operation_is_used() {
    let service = include_str!("../src/service.rs");
    let (_, service) = service
        .split_once("pub trait MailService")
        .expect("the trait");
    let names = service.split("fn ").skip(1);
    let names = names.filter_map(|rest| Some(rest.split_once('(')?.0.to_owned()));
    let is_called = |name: &str| TESTS.contains(&format!(".{name}(")) || in_quotes(name);
    assert_eq!(untested(names, is_called), NONE);
}

#[test]
fn every_control_is_used() {
    let pages = concat!(
        include_str!("../src/ui/compose.rs"),
        include_str!("../src/ui/dialogs.rs"),
        include_str!("../src/ui/listing.rs"),
        include_str!("../src/ui/mod.rs"),
        include_str!("../src/ui/newsletters.rs"),
        include_str!("../src/ui/reading.rs"),
        include_str!("../src/ui/search.rs"),
        include_str!("../src/ui/settings.rs"),
        include_str!("../src/ui/settings_dialogs.rs"),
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
    assert!(names.len() > 90, "{names:?}");
    // A name with something of the user's in it: the words before that.
    let is_used = |name: &str| match name.split_once('{') {
        None => in_quotes(name),
        Some(("", after)) => after
            .split_once('}')
            .is_some_and(|(_, end)| TESTS.contains(end)),
        Some((before, _)) => TESTS.contains(&format!("\"{before}")),
    };
    assert_eq!(untested(names, is_used), NONE);
}

/// Mail is for any service. Only these files may name one: the place that
/// knows which there are, what a service does, and what its answers mean.
#[test]
fn no_other_part_is_made_for_one_service() {
    const KNOW: &[&str] = &["services.rs", "proton.rs", "problem.rs", "testing.rs"];
    // Code for any mail that happens to be in a crate with this name, and
    // where the app takes its services in.
    const ANY: &[&str] = &[
        "proton_mail::",
        "proton_crypto::",
        "mod proton;",
        "proton::Proton;",
    ];
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for folder in [source.clone(), source.join("ui")] {
        let found = std::fs::read_dir(folder).expect("the code");
        files.extend(found.map(|file| file.expect("a file").path()));
    }
    let mut named = Vec::new();
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if !name.ends_with(".rs") || KNOW.contains(&&*name) {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("text");
        let code = text.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
        for line in code.lines() {
            let line = ANY
                .iter()
                .fold(line.to_owned(), |line, any| line.replace(any, ""));
            let line = line.to_lowercase();
            if ["proton", "icloud", "gmail", "outlook"]
                .iter()
                .any(|one| line.contains(one))
            {
                named.push(format!("{name}: {}", line.trim()));
            }
        }
    }
    assert_eq!(named, Vec::<String>::new());
}
