//! What works without a service: the pages, the terminal and the tools when
//! there is no account, or when Proton can't be reached. The account is made
//! up, and nothing here is sent anywhere.

use app_mcp::Tools;
use app_testkit::{Page, Scheme, Site};
use connectivity::TestService;
use connectivity_drive::mcp::DriveTools;
use connectivity_drive::{Hub, View};
use tokio::process::Command;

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
        let mut program = Command::new(env!("CARGO_BIN_EXE_connectivity-drive"));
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

    async fn fails(&self, arguments: &[&str]) -> String {
        let output = self.program().args(arguments).output().await.expect("runs");
        assert!(!output.status.success(), "{arguments:?} worked");
        String::from_utf8(output.stderr).expect("text")
    }
}

#[tokio::test]
async fn without_an_account_it_says_where_to_add_one() {
    let setup = Setup::new(&[]).await;
    let said = setup.fails(&["ls"]).await;
    assert_eq!(said, "There is no account yet. Add one in Connectivity.\n");
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("heading", "No accounts yet").await;
    page.check("no accounts").await;
}

#[tokio::test]
async fn every_page_says_that_the_service_cannot_be_reached() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Dark).await;
    page.see("heading", "Can't show this").await;
    page.read("Can't reach Proton. Check your internet connection.")
        .await;
    page.see("button", "Try again").await;
    page.check("a folder").await;
    page.click("button", "Trash").await;
    page.see("heading", "Can't show this").await;
    page.click("button", "Computers").await;
    page.see("heading", "Can't show this").await;

    // Views of all accounts name each one that failed.
    page.click("button", "Shared, all accounts").await;
    page.read("one@example.org (Proton): Can't reach Proton")
        .await;
    page.read("two@example.org (Proton): Can't reach Proton")
        .await;
    page.check("shared").await;
    page.click("button", "two@example.org Proton").await;
    page.see("list", "two@example.org (Proton)").await;
    page.check("another account").await;

    page.click("button", "Settings").await;
    page.see("heading", "Settings").await;
    page.check("settings").await;
    page.click("button", "Transfers").await;
    page.read("Uploads, downloads and copies appear here.")
        .await;
    page.write("searchbox", "Search files in all accounts", "budget")
        .await;
    page.see("heading", "Search: budget").await;
    page.check("search").await;
}

#[tokio::test]
async fn menus_and_questions_work_with_the_keyboard() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.focus("button", "New").await;
    page.press("Enter").await;
    page.see("button", "New folder").await;
    page.check("the menu").await;
    page.press("Escape").await;
    page.gone("button", "New folder").await;
    page.focused("New").await;

    page.press("Enter").await;
    page.focus("button", "New folder").await;
    page.press("Enter").await;
    page.see("dialog", "New folder").await;
    page.focused("Name of the folder").await;
    page.check("a new folder").await;
    page.press("Escape").await;
    page.focused("New").await;

    page.click("button", "Upload").await;
    page.see("dialog", "Upload").await;
    page.check("uploading").await;
    // The page goes on after a file is chosen, and says what is wrong.
    let file = setup.folder.path().join("a.txt");
    std::fs::write(&file, "a").expect("writes");
    page.choose("upload-files", &file).await;
    page.click("button", "Start upload").await;
    page.read("Can't reach Proton.").await;
    page.see("dialog", "Upload").await;
    page.click("button", "Cancel").await;
    page.gone("dialog", "Upload").await;
}

#[tokio::test]
async fn the_terminal_goes_on_without_the_service() {
    let setup = Setup::new(&["one@example.org"]).await;
    let says = async |arguments: &[&str]| {
        let output = setup.program().args(arguments).output().await;
        let output = output.expect("runs");
        assert!(output.status.success(), "{arguments:?} failed");
        String::from_utf8(output.stdout).expect("text")
    };
    assert!(says(&["accounts"]).await.contains("one@example.org"));
    let accounts: serde_json::Value =
        serde_json::from_str(&says(&["accounts", "--json"]).await).expect("JSON");
    assert_eq!(accounts[0]["address"], "one@example.org");
    assert!(says(&["storage"]).await.contains("Can't reach Proton"));

    for command in ["accept", "decline"] {
        let said = setup.fails(&[command, "nobody", "x"]).await;
        assert_eq!(said, "There is no account nobody.\n");
    }
    let said = setup.fails(&["computers", "nobody"]).await;
    assert_eq!(said, "There is no account nobody.\n");
    let said = setup.fails(&["put", "a.txt", "--to", "/"]).await;
    assert!(said.starts_with("Can't reach Proton."), "{said}");
    // What the command itself refuses.
    for wrong in [
        &["unshare", "/a"][..],
        &["link", "/a", "--remove", "--password"],
        &["cp", "/a", "/b", "--if-taken", "overwrite"],
        &["share", "/a", "a@example.org", "manage"],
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
    let call =
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"NAME","arguments":{}}}"#;
    let mut input = program.stdin.take().expect("is open");
    for tool in ["list_accounts", "get_storage"] {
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
async fn files_are_only_for_those_with_the_key() {
    let setup = Setup::new(&["one@example.org"]).await;
    let mut program = setup.program();
    let site = Site::start(program.args(["web", "--address", "127.0.0.1:0"])).await;
    let (address, _) = site.link().split_once("/?key=").expect("a key");
    let client = reqwest::Client::new();
    let get = client
        .get(format!("{address}/file?item=id:x/my/y"))
        .send()
        .await;
    assert_eq!(get.expect("answers").status(), 401);
    let post = client
        .post(format!("{address}/receive/x?path=a"))
        .body("x")
        .send()
        .await;
    assert_eq!(post.expect("answers").status(), 401);
}

#[tokio::test]
async fn what_belonged_to_an_account_goes_with_it() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let accounts =
        accounts_client::Accounts::at(setup.service.socket(), accounts_client::App::Drive);
    let folder = setup.folder.path().join("drive");
    std::fs::create_dir(&folder).expect("makes");
    let kept = folder.join("index-test-one@example.org.json");
    let gone = folder.join("index-someone-else.json");
    std::fs::write(&kept, "{}").expect("writes");
    std::fs::write(&gone, "{}").expect("writes");
    let hub = Hub::new(accounts, folder);
    hub.forget_gone().await.expect("forgets");
    assert!(kept.exists() && !gone.exists());

    assert!(hub.find_account("ONE@example.org").await.is_ok());
    assert!(hub.find_account("nobody").await.is_err());
    let together = hub.view(&View::Recent).await.expect("asks");
    assert_eq!((together.found.len(), together.failed.len()), (0, 2));
    let named = hub
        .place("Nobody:/a.txt")
        .await
        .err()
        .expect("refused")
        .to_string();
    assert!(named.contains("There is no account Nobody."), "{named}");
}

/// What can't be taken back is marked, so that assistants ask first.
#[test]
fn every_tool_says_what_it_does() {
    let tools = DriveTools::default().list();
    let mut names: Vec<String> = tools.iter().map(|tool| format!("{tool:?}")).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!((names.len(), all), (34, 34));
    for name in ["delete_forever", "invite", "set_link", "stop_sharing"] {
        let tool = names
            .iter()
            .find(|tool| tool.contains(&format!("name: \"{name}\"")));
        assert!(tool.expect("is there").contains("kind: Destroys"), "{name}");
    }
}

#[tokio::test]
async fn a_large_file_is_chosen_without_stopping_the_page() {
    let setup = Setup::new(&["someone.with.a.long.name@example.org"]).await;
    let big = setup.folder.path().join("big.bin");
    std::fs::write(&big, vec![1; 60 * 1024 * 1024]).expect("a file");
    let (_site, page) = setup.open(Scheme::Light).await;
    for _ in 0..3 {
        page.click("button", "Upload").await;
        page.see("dialog", "Upload").await;
        page.choose("upload-files", &big).await;
        page.read("big.bin").await;
        page.check("a chosen file").await;
        page.focused("Upload").await;
        page.press("Escape").await;
        page.gone("dialog", "Upload").await;
    }
}

#[tokio::test]
async fn the_same_page_of_another_account_is_read_again() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.click("button", "Computers").await;
    page.see("heading", "Can't show this").await;
    page.click("button", "two@example.org Proton").await;
    page.see("list", "two@example.org (Proton)").await;
    // Both say the same without the service, so the first one gets a mark.
    page.until(
        "a mark",
        "(document.querySelector('main [role=alert]').dataset.first = 'yes')",
    )
    .await;
    page.until(
        "the other account's button",
        "(document.querySelector('[aria-label=\"two@example.org (Proton)\"] li:nth-child(2) button').click(), true)",
    )
    .await;
    page.until(
        "the other account's page",
        "!document.querySelector('[data-first]') && !!document.querySelector('main [role=alert]')",
    )
    .await;
}
