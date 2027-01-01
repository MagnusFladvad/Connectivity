//! What works without a service: the pages, the terminal and the tools when
//! there is no account, or when Proton can't be reached. The account is made
//! up, and nothing here is sent anywhere.

use accounts_client::{App, Failure, Way};
use app_testkit::{Page, Scheme, Site};
use connectivity::TestService;
use tokio::process::Command;

const OFFLINE: &str = "Can't reach Proton. Check your internet connection.";

struct Setup {
    service: TestService,
    folder: tempfile::TempDir,
}

impl Setup {
    async fn new(addresses: &[&str]) -> Self {
        Self::signed_in(addresses, Way::ALL).await
    }

    /// With accounts that are signed in only in these ways.
    async fn signed_in(addresses: &[&str], ways: &[Way]) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        for address in addresses {
            TestService::add_account_with(folder.path(), address, ways).await;
        }
        let service = TestService::start(folder.path());
        Self { service, folder }
    }

    fn program(&self) -> Command {
        let mut program = Command::new(env!("CARGO_BIN_EXE_connectivity-calendar"));
        program
            .env("CONNECTIVITY_ACCOUNTS_SOCKET", self.service.socket())
            .env("XDG_DATA_HOME", self.folder.path())
            .env("TZ", "Europe/Oslo")
            .stdin(std::process::Stdio::null());
        program
    }

    async fn open(&self, scheme: Scheme) -> (Site, Page) {
        let mut program = self.program();
        let site = Site::start(program.args(["web", "--address", "127.0.0.1:0"])).await;
        let page = Page::open(site.link(), scheme).await;
        (site, page)
    }

    async fn says(&self, arguments: &[&str]) -> (String, String) {
        let output = self.program().args(arguments).output().await.expect("runs");
        assert!(output.status.success(), "{arguments:?} failed");
        let text = |bytes| String::from_utf8(bytes).expect("text");
        (text(output.stdout), text(output.stderr))
    }

    async fn fails(&self, arguments: &[&str]) -> String {
        let output = self.program().args(arguments).output().await.expect("runs");
        assert!(!output.status.success(), "{arguments:?} worked");
        String::from_utf8(output.stderr).expect("text")
    }
}

#[tokio::test]
async fn without_an_account_it_says_where_to_add_one() {
    let setup = Setup::new(&[]).await;
    let said = setup
        .fails(&["new", "--title", "x", "--start", "2027-01-14"])
        .await;
    assert!(said.starts_with("There is no account yet."), "{said}");
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("heading", "No accounts yet").await;
    page.check("no accounts").await;
}

#[tokio::test]
async fn an_account_signed_in_only_for_drive_says_what_it_needs() {
    let setup = Setup::signed_in(&["drive@example.org"], &[Way::ServicePage]).await;
    let needed = Failure::NeedsSignIn(App::Calendar, Way::Password).to_string();
    let (_site, page) = setup.open(Scheme::Light).await;
    page.read(&format!("drive@example.org (Proton): {needed}"))
        .await;
    page.check("an account without the sign-in").await;
    let said = setup
        .fails(&["new", "--title", "x", "--start", "2027-01-14"])
        .await;
    assert!(said.contains(&needed), "{said}");
}

#[tokio::test]
async fn the_calendar_works_while_the_service_cannot_be_reached() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Dark).await;
    // Each account that failed is named, and the calendar is still there.
    page.read(&format!("one@example.org (Proton): {OFFLINE}"))
        .await;
    page.read(&format!("two@example.org (Proton): {OFFLINE}"))
        .await;
    page.see("button", "Try again").await;
    page.check("a month").await;
    // An account folds away, and is still folded the next time.
    let is = |states: &str| {
        format!(
            r#"[...document.querySelectorAll(".account > button")]
            .map((one) => one.ariaExpanded).join(" ") === "{states}""#
        )
    };
    page.until("both unfolded", &is("true true")).await;
    page.click("button", "one@example.org Proton").await;
    page.until("one folded", &is("false true")).await;
    let (_site, again) = setup.open(Scheme::Light).await;
    again.until("still folded", &is("false true")).await;

    page.click("button", "Go to date").await;
    page.see("dialog", "Go to date").await;
    page.check("go to date").await;
    page.set("Date", "Date", "2021-01-14").await;
    page.click("button", "Show").await;
    page.see("heading", "January 2021").await;
    page.see("rowheader", "53").await;
    page.click("button", "Next month").await;
    page.see("heading", "February 2021").await;
    page.click("button", "Previous month").await;
    page.click("button", "Thu 14 January 2021").await;
    page.see("heading", "Thu 14 January 2021").await;
    page.check("a day").await;
    page.click("button", "Next day").await;
    page.see("heading", "Fri 15 January 2021").await;
    page.click("button", "Week").await;
    page.see("heading", "11 to 17 January 2021").await;
    page.check("a week").await;
    page.click("button", "Work week").await;
    page.see("heading", "11 to 15 January 2021").await;
    page.click("button", "3 days").await;
    page.see("heading", "15 to 17 January 2021").await;
    page.check("three days").await;
    page.click("button", "Next 3 days").await;
    page.see("heading", "18 to 20 January 2021").await;
    page.click("button", "Previous 3 days").await;
    page.click("button", "Week").await;
    page.click("button", "Previous week").await;
    page.see("heading", "4 to 10 January 2021").await;
    page.click("button", "Today").await;
    page.gone("heading", "4 to 10 January 2021").await;
    page.click("button", "Month").await;

    page.click("button", "Invitations").await;
    page.see("heading", "Invitations").await;
    page.read(&format!("one@example.org (Proton): {OFFLINE}"))
        .await;
    page.check("invitations").await;
    page.write("searchbox", "Search events", "dinner").await;
    page.see("heading", "Search: dinner").await;
    page.check("a search").await;
    page.click("button", "Calendar").await;

    page.click("button", "New event").await;
    page.see("heading", "That did not work").await;
    page.click("button", "Close").await;
    page.click("button", "Settings").await;
    page.click("button", "Refresh").await;
}

#[tokio::test]
async fn settings_are_kept() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (site, page) = setup.open(Scheme::Light).await;
    page.click("button", "Settings").await;
    page.see("heading", "In this app").await;
    page.check("settings").await;
    page.set("combobox", "Opens in", "Week").await;
    page.set("combobox", "Week starts on", "Sunday").await;
    page.click("switch", "Week numbers").await;
    page.set("combobox", "Second time zone", "America/New_York")
        .await;
    page.click("switch", "Keyboard shortcuts").await;
    page.set("combobox", "Time zone", "Asia/Tokyo").await;
    let stored = setup
        .folder
        .path()
        .join("connectivity/calendar/settings.json");
    for _ in 0..100 {
        let text = std::fs::read_to_string(&stored).unwrap_or_default();
        if text.contains("Asia/Tokyo") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    drop((site, page));

    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("button", "Next week").await;
    page.read("New York").await;
    page.check("a week with two clocks").await;
    // The shortcuts are off.
    page.focus("button", "Next week").await;
    page.press("5").await;
    page.press("g").await;
    page.see("button", "Next week").await;
    assert!(!page.has("dialog", "Go to date").await);
    page.click("button", "Month").await;
    page.see("columnheader", "Sun").await;
    assert!(!page.has("columnheader", "Wk").await);
}

#[tokio::test]
async fn single_keys_are_shortcuts() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("button", "Next month").await;
    page.press("g").await;
    page.see("dialog", "Go to date").await;
    page.set("Date", "Date", "2021-01-14").await;
    // Not while a question is open.
    page.focus("button", "Show").await;
    page.press("1").await;
    page.click("button", "Show").await;
    page.see("heading", "January 2021").await;
    page.press("j").await;
    page.see("heading", "February 2021").await;
    page.press("k").await;
    page.see("heading", "January 2021").await;
    for (key, heading) in [
        ("1", "Thu 14 January 2021"),
        ("2", "14 to 16 January 2021"),
        ("3", "11 to 15 January 2021"),
        ("4", "11 to 17 January 2021"),
        ("5", "January 2021"),
    ] {
        page.press(key).await;
        page.see("heading", heading).await;
    }
    // Typing is only typing.
    page.focus("searchbox", "Search events").await;
    page.press("j").await;
    page.see("heading", "Search: j").await;
    page.click("button", "Calendar").await;
    page.see("heading", "January 2021").await;
    // To today: a past month, so that this works on every day.
    page.press("t").await;
    page.gone("heading", "January 2021").await;
    page.press("n").await;
    page.see("heading", "That did not work").await;
}

#[tokio::test]
async fn questions_work_with_the_keyboard() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.focus("button", "Go to date").await;
    page.press("Enter").await;
    page.see("dialog", "Go to date").await;
    page.focused("Date").await;
    page.press("Escape").await;
    page.focused("Go to date").await;

    page.click("button", "Settings").await;
    page.click("button", "New calendar").await;
    page.see("dialog", "New calendar").await;
    page.focused("Name").await;
    page.check("a new calendar").await;
    page.press("Escape").await;
    page.focused("New calendar").await;
    page.click("button", "Subscribe from a link").await;
    page.see("dialog", "Subscribe from a link").await;
    page.focused("Link").await;
    page.check("a link").await;
    page.click("button", "Cancel").await;
    page.click("button", "Public holidays").await;
    page.see("dialog", "Public holidays").await;
    page.read(OFFLINE).await;
    page.check("holidays").await;
    page.click("button", "Cancel").await;
}

#[tokio::test]
async fn the_terminal_goes_on_without_the_service() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (accounts, _) = setup.says(&["accounts"]).await;
    assert!(accounts.contains("one@example.org"));
    let (accounts, _) = setup.says(&["accounts", "--json"]).await;
    let accounts: serde_json::Value = serde_json::from_str(&accounts).expect("JSON");
    assert_eq!(accounts[0]["address"], "one@example.org");
    let one = &setup;
    // Each waits for the service before it gives up, so they wait together.
    let mut waiting = Vec::new();
    for command in [
        &["calendars"][..],
        &["agenda"],
        &["agenda", "2027-01-14", "--days", "1"],
        &["search", "dinner"],
        &["invitations"],
    ] {
        waiting.push(async move {
            let (_, said) = one.says(command).await;
            assert_eq!(
                said,
                format!("one@example.org (Proton): {OFFLINE}\n"),
                "{command:?}"
            );
        });
    }
    futures_util::future::join_all(waiting).await;
    let (agenda, _) = setup.says(&["agenda", "--json"]).await;
    let agenda: serde_json::Value = serde_json::from_str(&agenda).expect("JSON");
    assert_eq!(agenda["zone"], "Europe/Oslo");
    assert_eq!(agenda["failed"][0]["name"], "one@example.org (Proton)");

    let mut waiting = Vec::new();
    for command in [
        &["holidays"][..],
        &["new", "--title", "x", "--start", "2027-01-14"],
        &["default", "Personal"],
        &["rm-calendar", "Personal", "--yes"],
    ] {
        waiting.push(async move {
            let said = one.fails(command).await;
            assert!(said.contains("Can't reach Proton"), "{command:?}: {said}");
        });
    }
    futures_util::future::join_all(waiting).await;
    let said = setup.fails(&["show", "dinner"]).await;
    assert_eq!(said, "Event: \"dinner\" is not like id:… from a listing.\n");
    let said = setup.fails(&["agenda", "--account", "nobody"]).await;
    assert_eq!(said, "There is no account nobody.\n");
    let said = setup.fails(&["import", "/nowhere.ics"]).await;
    assert!(said.contains("/nowhere.ics"), "{said}");
    // What the command itself refuses.
    for wrong in [
        &["agenda", "tomorrow"][..],
        &["agenda", "--days", "0"],
        &["rm", "id:x", "--scope", "some"],
        &["new", "--until", "2027-01-14", "--times", "3"],
    ] {
        assert!(setup.fails(wrong).await.starts_with("error: "), "{wrong:?}");
    }
}

#[tokio::test]
async fn an_assistant_talks_to_the_program() {
    use tokio::io::AsyncWriteExt;
    let setup = Setup::new(&["one@example.org"]).await;
    let mut program = setup.program();
    program.arg("mcp").stdin(std::process::Stdio::piped());
    let mut program = program
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("starts");
    let mut input = program.stdin.take().expect("is open");
    for (tool, arguments) in [
        ("list_accounts", "{}"),
        ("list_events", r#"{"first":"2027-01-14"}"#),
        (
            "list_events",
            r#"{"first":"2027-01-14","last":"2027-01-13"}"#,
        ),
        ("import_events", r#"{"calendar":"Personal","file":"a.ics"}"#),
    ] {
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{{"name":"{tool}","arguments":{arguments}}}}}"#
        );
        input
            .write_all(format!("{line}\n").as_bytes())
            .await
            .expect("writes");
    }
    // The end of its input ends it.
    drop(input);
    let output = program.wait_with_output().await.expect("ends");
    let output = String::from_utf8(output.stdout).expect("text");
    let answers: Vec<&str> = output.lines().collect();
    assert_eq!(answers.len(), 4, "one line for each: {output}");
    assert!(output.contains("one@example.org") && output.contains("Can't reach Proton"));
    assert!(output.contains("last: must be from 0 to 400 days after first"));
    assert!(output.contains("file: must be a full path"));
}

#[tokio::test]
async fn an_account_that_calendar_may_not_use_is_not_there() {
    let setup = Setup::new(&["one@example.org"]).await;
    let accounts = accounts_client::Accounts::at(setup.service.socket(), App::Calendar);
    assert_eq!(accounts.list().await.expect("lists").len(), 1);
}

/// Else a test takes something for deleted before the question about it is
/// even closed.
#[tokio::test]
async fn nothing_counts_as_gone_behind_a_question() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("button", "Next month").await;
    page.click("button", "Go to date").await;
    page.see("dialog", "Go to date").await;
    assert!(!page.has("button", "Next month").await);
    let gone = page.gone("button", "Next month");
    let waited = tokio::time::timeout(std::time::Duration::from_secs(2), gone).await;
    assert!(waited.is_err(), "it is only covered");
}
