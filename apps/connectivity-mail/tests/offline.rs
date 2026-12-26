//! What works without a service: the pages, the terminal and the tools when
//! there is no account, or when Proton can't be reached. The accounts are made
//! up, and nothing here is sent anywhere.

use accounts_client::Way;
use app_mcp::Tools;
use app_testkit::{Page, Scheme, Site};
use connectivity::TestService;
use connectivity_mail::mcp::MailTools;
use connectivity_mail::{Hub, Query, Role};
use tokio::process::Command;

const UNREACHED: &str = "Can't reach Proton. Check your internet connection.";

struct Setup {
    service: TestService,
    folder: tempfile::TempDir,
}

impl Setup {
    async fn new(addresses: &[&str]) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        for address in addresses {
            TestService::add_account(folder.path(), address).await;
        }
        let service = TestService::start(folder.path());
        Self { service, folder }
    }

    fn program(&self) -> Command {
        let mut program = Command::new(env!("CARGO_BIN_EXE_connectivity-mail"));
        program
            .env("CONNECTIVITY_ACCOUNTS_SOCKET", self.service.socket())
            .env("XDG_DATA_HOME", self.folder.path())
            .stdin(std::process::Stdio::null());
        program
    }

    async fn open(&self, scheme: Scheme) -> (Site, Page) {
        let mut program = self.program();
        let site = Site::start(program.args(["web", "--address", "127.0.0.1:0"])).await;
        let page = Page::open(site.link(), scheme).await;
        (site, page)
    }

    async fn says(&self, arguments: &[&str]) -> String {
        let output = self.program().args(arguments).output().await.expect("runs");
        assert!(output.status.success(), "{arguments:?} failed");
        String::from_utf8(output.stdout).expect("text")
    }

    async fn fails(&self, arguments: &[&str]) -> String {
        let output = self.program().args(arguments).output().await.expect("runs");
        assert!(!output.status.success(), "{arguments:?} worked");
        String::from_utf8(output.stderr).expect("text")
    }

    fn hub(&self) -> Hub {
        let accounts =
            accounts_client::Accounts::at(self.service.socket(), accounts_client::App::Mail);
        Hub::new(accounts, self.folder.path().join("mail"))
    }
}

#[tokio::test]
async fn without_an_account_it_says_where_to_add_one() {
    let setup = Setup::new(&[]).await;
    let said = setup.fails(&["folders"]).await;
    assert!(said.starts_with("Mail has no account yet."), "{said}");
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("heading", "No accounts yet").await;
    page.gone("button", "New message").await;
    page.check("no accounts").await;
}

#[tokio::test]
async fn every_page_says_that_the_service_cannot_be_reached() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Dark).await;
    // A list of all accounts names each one that failed.
    page.see("heading", "one@example.org (Proton) does not answer")
        .await;
    page.see("heading", "two@example.org (Proton) does not answer")
        .await;
    page.check("all inboxes").await;
    page.click("button", "Show details").await;
    page.read(UNREACHED).await;
    page.see("button", "Copy details").await;
    page.see("button", "Hide details").await;

    page.click("button", "Archive").await;
    page.see("heading", "Can't show this").await;
    page.click("button", "Try again").await;
    page.click("button", "Refresh").await;
    page.see("link", "Open in browser").await;
    page.click("button", "Go back").await;
    page.see("heading", "All inboxes").await;
    page.click("button", "two@example.org Proton").await;
    page.see("list", "two@example.org (Proton)").await;
    page.check("another account").await;
}

/// `check` looks at every page in five sizes, also a phone's.
#[tokio::test]
async fn long_addresses_fit_in_every_window() {
    let long = "a.rather.long.name.of.somebody@mail.organization.example.org";
    let longer = format!("another.{long}");
    let setup = Setup::new(&[long, &longer]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("heading", &format!("{long} (Proton) does not answer"))
        .await;
    page.click("button", &format!("{longer} Proton")).await;
    page.check("long addresses").await;
    for place in ["Newsletters", "Search", "Settings"] {
        page.click("button", place).await;
        page.check(place).await;
    }
}

#[tokio::test]
async fn another_page_starts_at_its_top() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.resize(1200, 400).await;
    page.click("button", "Search").await;
    page.see("heading", "Only show").await;
    page.until(
        "the page is scrolled down",
        "(() => { const body = document.querySelector('.body'); \
         body.scrollTop = 200; return body.scrollTop === 200; })()",
    )
    .await;
    page.click("button", "Newsletters").await;
    page.see("heading", "Newsletters").await;
    page.until(
        "the next page is at its top",
        "document.querySelector('.body').scrollTop === 0",
    )
    .await;
}

#[tokio::test]
async fn an_account_without_the_sign_in_for_mail_says_so() {
    const NEEDS: &str = "Mail needs a sign-in with your password. Open Connectivity to do that.";
    let folder = tempfile::tempdir().expect("a folder");
    let ways = [Way::ServicePage];
    TestService::add_account_with(folder.path(), "one@example.org", &ways).await;
    let service = TestService::start(folder.path());
    let setup = Setup { service, folder };
    let said = setup.fails(&["folders"]).await;
    assert!(said.contains(NEEDS), "{said}");
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("button", "New message").await;
    page.click("button", "Show details").await;
    page.read(NEEDS).await;
    page.check("a missing sign-in").await;
}

#[tokio::test]
async fn newsletters_and_settings_say_it_too() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.click("button", "Newsletters").await;
    page.read(&format!("one@example.org (Proton): {UNREACHED}"))
        .await;
    page.read(&format!("two@example.org (Proton): {UNREACHED}"))
        .await;
    page.set("combobox", "Sort by", "A to Z").await;
    page.check("newsletters").await;

    page.click("button", "Settings").await;
    page.see("heading", "Can't show the settings").await;
    page.see("link", "All settings in the browser").await;
    page.check("settings").await;
}

#[tokio::test]
async fn writing_and_searching_say_it_too() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Dark).await;
    // Nothing to write with, but the page stays where it is.
    page.click("button", "New message").await;
    page.see("heading", "That did not work").await;
    page.read(UNREACHED).await;
    page.check("a problem").await;

    page.write("searchbox", "Search mail in all accounts", "budget")
        .await;
    page.see("heading", "Search results").await;
    page.check("search results").await;
}

#[tokio::test]
async fn a_search_is_put_together_with_the_keyboard() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    // The last of the side's entries, by the way the Tab key goes.
    page.focus("button", "Search").await;
    page.press("Enter").await;
    page.see("heading", "Only show").await;
    page.check("the search form").await;
    page.read("Choose one account to search in its own folders")
        .await;
    page.set("combobox", "Search in", "two@example.org (Proton)")
        .await;
    page.see("combobox", "Address").await;
    page.click("button", "Search tips").await;
    page.read("In two@example.org (Proton), words are searched for only in subjects")
        .await;
    page.click("checkbox", "Has file").await;
    page.click("button", "Clear").await;
    page.read("Choose one account to search in its own folders")
        .await;
    page.write("textbox", "Words", "trip").await;
    page.press("Enter").await;
    page.see("heading", "Search results").await;
}

#[tokio::test]
async fn menus_work_with_the_keyboard() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.focus("button", "Filter").await;
    page.press("Enter").await;
    page.see("button", "Unread: off").await;
    page.check("the menu").await;
    page.press("Escape").await;
    page.gone("button", "Unread: off").await;
    page.focused("Filter").await;
    page.press("Enter").await;
    page.click("button", "Unread: off").await;
    page.see("button", "Filter (1)").await;
    page.click("button", "Newest first").await;
    page.see("button", "Oldest first").await;
}

#[tokio::test]
async fn the_terminal_goes_on_without_the_service() {
    let setup = Setup::new(&["one@example.org"]).await;
    assert!(setup.says(&["accounts"]).await.contains("one@example.org"));
    let accounts = setup.says(&["accounts", "--json"]).await;
    let accounts: serde_json::Value = serde_json::from_str(&accounts).expect("JSON");
    assert_eq!(accounts["accounts"][0]["address"], "one@example.org");
    let said = setup.fails(&["folders", "--account", "nobody"]).await;
    assert_eq!(said, "There is no account nobody.\n");
    let said = setup.fails(&["folders"]).await;
    assert_eq!(said, format!("{UNREACHED}\n"));
    // What the command itself refuses.
    let said = setup.fails(&["read"]).await;
    assert!(said.starts_with("error: "), "{said}");
    let said = setup.fails(&["read", "none"]).await;
    assert!(said.starts_with("none is no mail."), "{said}");
}

#[tokio::test]
async fn nothing_is_deleted_or_reported_without_a_yes() {
    let setup = Setup::new(&["one@example.org"]).await;
    let mail = "id:test-one@example.org/x";
    // Its input is closed, so nobody can say yes.
    for wanted in [
        &["delete", mail][..],
        &["expire", mail, "--at", "2099-01-01"],
        &["discard", mail],
        &["report-phishing", mail],
    ] {
        let said = setup.fails(wanted).await;
        assert!(
            !said.contains("Can't reach"),
            "{wanted:?} was tried: {said}"
        );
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
    let call =
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"NAME","arguments":{}}}"#;
    let mut input = program.stdin.take().expect("is open");
    for tool in ["list_accounts", "list_folders"] {
        let line = format!("{}\n", call.replace("NAME", tool));
        input.write_all(line.as_bytes()).await.expect("writes");
    }
    // The end of its input ends it.
    drop(input);
    let output = program.wait_with_output().await.expect("ends");
    let output = String::from_utf8(output.stdout).expect("text");
    let answers: Vec<&str> = output.lines().collect();
    assert_eq!(answers.len(), 2, "one line for each: {output}");
    assert!(output.contains("one@example.org") && output.contains("Can't reach Proton"));
}

#[tokio::test]
async fn mails_are_only_for_those_with_the_key() {
    let setup = Setup::new(&["one@example.org"]).await;
    let mut program = setup.program();
    let site = Site::start(program.args(["web", "--address", "127.0.0.1:0"])).await;
    let (address, _) = site.link().split_once("/?key=").expect("a key");
    let client = reqwest::Client::new();
    for page in ["file?mail=id:x/y&file=z", "mail?mail=id:x/y"] {
        let get = client.get(format!("{address}/{page}")).send().await;
        assert_eq!(get.expect("answers").status(), 401, "{page}");
    }
    let post = client
        .post(format!("{address}/receive/x?path=a"))
        .body("x")
        .send()
        .await;
    assert_eq!(post.expect("answers").status(), 401);
}

#[tokio::test]
async fn one_account_that_fails_is_named() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let hub = setup.hub();
    let inbox = Query::role(Role::Inbox);
    let mails = hub.list(None, &inbox, 1).await.expect("asks");
    assert_eq!((mails.found.len(), mails.failed.len()), (0, 2));
    assert!(!mails.more);
    let one = hub.find_account(Some("ONE@example.org")).await;
    let one = one.expect("is there");
    let titled = hub.find_account(Some(&one.title())).await;
    assert_eq!(titled.expect("is there").id, one.id);
    let alone = hub.list(Some(&one), &inbox, 1).await;
    assert_eq!(alone.expect_err("fails").to_string(), UNREACHED);
    assert!(hub.find_account(Some("nobody")).await.is_err());
    let newsletters = hub.newsletters().await.expect("asks");
    assert_eq!(newsletters.failed.len(), 2);
}

/// What can't be taken back is marked, so that assistants ask first.
#[test]
fn every_tool_says_what_it_does() {
    let tools = MailTools::default().list();
    let mut names: Vec<&str> = tools.iter().map(app_mcp::Tool::name).collect();
    let all = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), all);
    let kind = |name: &str| {
        let tool = tools.iter().find(|tool| tool.name() == name);
        format!("{:?}", tool.expect("is there"))
    };
    for name in ["delete_forever", "send_draft", "discard_draft", "trust_key"] {
        assert!(kind(name).contains("kind: Destroys"), "{name}");
    }
}
