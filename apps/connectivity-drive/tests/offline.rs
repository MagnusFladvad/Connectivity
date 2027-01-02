//! What works without a service: the pages and the tools when
//! there is no account, or when Proton can't be reached. The account is made
//! up, and nothing here is sent anywhere.

#[path = "common/drops.rs"]
mod drops;

use app_mcp::Tools;
use app_testkit::{Alone, Desk, Page, Scheme, Site, asks};
use connectivity::TestService;
use connectivity_drive::mcp::DriveTools;
use connectivity_drive::{Backend, Drive, Hub, View, ui};
use drops::take_drops;
use serde_json::{Value, json};
use std::sync::Arc;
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

    async fn open(&self, scheme: Scheme) -> (Site, Page) {
        let mut window = Desk::new(self.folder.path()).command(WINDOW);
        window.env("CONNECTIVITY_ACCOUNTS_SOCKET", self.service.socket());
        // A browser tells only the names of chosen files, which are here.
        let site = Site::start(window.current_dir(self.folder.path())).await;
        let page = Page::open(site.link(), scheme).await;
        (site, page)
    }
}

const WINDOW: Alone = Alone {
    test: "be_the_window",
};

/// Not a test: the others run it, in an environment of its own.
#[tokio::test]
async fn be_the_window() {
    WINDOW.run(|| ui::program(Backend::default())).await;
}

#[tokio::test]
async fn without_an_account_it_says_where_to_add_one() {
    let setup = Setup::new(&[]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.see("heading", "No accounts yet").await;
    page.check("no accounts").await;
}

#[tokio::test]
async fn every_page_says_that_the_service_cannot_be_reached() {
    let setup = Setup::new(&["one@example.org", "two@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Dark).await;
    page.see("heading", "All files").await;
    page.click("button", "one@example.org Proton").await;
    page.see("heading", "Can't show this").await;
    page.read("Can't reach Proton. Check your internet connection.")
        .await;
    page.see("button", "Try again").await;
    page.check("a folder").await;

    // Views of all accounts name each one that failed.
    page.click("button", "Shared").await;
    page.read("one@example.org (Proton): Can't reach Proton")
        .await;
    page.read("two@example.org (Proton): Can't reach Proton")
        .await;
    page.check("shared").await;
    page.click("button", "Trash").await;
    page.read("one@example.org (Proton): Can't reach Proton")
        .await;

    page.click("button", "Settings").await;
    page.see("heading", "Settings").await;
    page.check("settings").await;
    page.click("button", "Transfers").await;
    page.read("What is on its way appears here.").await;
    page.write("searchbox", "Search files in all accounts", "budget")
        .await;
    page.see("heading", "Search: budget").await;
    page.check("search").await;
}

#[tokio::test]
async fn questions_work_with_the_keyboard() {
    let setup = Setup::new(&["one@example.org"]).await;
    let (_site, page) = setup.open(Scheme::Light).await;
    page.click("button", "All files").await;
    page.click("button", "one@example.org Proton").await;
    page.see("heading", "one@example.org").await;
    page.focus("button", "New folder").await;
    page.press("Enter").await;
    page.see("dialog", "New folder").await;
    page.focused("Name of the folder").await;
    page.check("a new folder").await;
    page.press("Escape").await;
    page.gone("dialog", "New folder").await;
    page.focused("New folder").await;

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
async fn an_assistant_talks_to_the_program() {
    let setup = Setup::new(&["one@example.org"]).await;
    let mut program = Command::new(env!("CARGO_BIN_EXE_connectivity-drive"));
    program
        .env("CONNECTIVITY_ACCOUNTS_SOCKET", setup.service.socket())
        .env("XDG_DATA_HOME", setup.folder.path());
    let calls = [("list_accounts", json!({})), ("get_storage", json!({}))];
    let answers = asks(program, &calls).await;
    let [accounts, storage] = &answers[..] else {
        panic!("one line for each: {answers:?}");
    };
    assert!(accounts.to_string().contains("one@example.org"));
    assert!(storage.to_string().contains("Can't reach Proton"));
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
    hub.forget_gone(&hub.accounts().await.expect("lists"));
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

#[tokio::test]
async fn an_assistant_chooses_what_is_on_this_computer() {
    let setup = Setup::new(&["one@example.org"]).await;
    let accounts =
        accounts_client::Accounts::at(setup.service.socket(), accounts_client::App::Drive);
    let folder = setup.folder.path().join("drive");
    // Nothing here runs the keeper or shows mounts: only the choices change.
    let hub = Hub::new(accounts, folder);
    let tools = DriveTools::new(Drive::new(Arc::new(hub)));
    let call = async |tool: &str, given: Value| tools.call(tool, &given).await;
    let done = Ok(json!({ "done": true }));

    for what in ["everything", "/"] {
        let rule = json!({ "what": what, "rule": "always-keep" });
        assert_eq!(call("set_download_rule", rule).await, done);
    }
    let rules = call("list_download_rules", json!({})).await.expect("lists");
    assert_eq!(
        rules["rules"],
        json!([
            { "what": "everything", "rule": "always-keep" },
            { "what": "one@example.org:/", "rule": "always-keep" },
        ])
    );
    let account = json!({ "what": "one@example.org:/" });
    assert_eq!(call("remove_download_rule", account.clone()).await, done);
    let again = call("remove_download_rule", account.clone()).await;
    assert!(again.expect_err("refused").contains("no rule of its own"));

    let at = setup.folder.path().join("here");
    let there = setup.folder.path().join("there");
    let early = call("unmount", account).await;
    assert!(early.expect_err("refused").contains("is not mounted"));
    let mounted = json!({ "what": "everything", "at": at });
    assert_eq!(call("mount", mounted.clone()).await, done);
    let twice = call("mount", mounted).await;
    assert!(twice.expect_err("refused").contains("mounted already"));
    let inside = json!({ "what": "/", "at": at.join("x") });
    let inside = call("mount", inside).await;
    assert!(inside.expect_err("refused").contains("is inside"));
    let moved = json!({ "what": "everything", "at": there });
    assert_eq!(call("change_mount_place", moved).await, done);
    let mounts = call("list_mounts", json!({})).await.expect("lists");
    assert_eq!(
        mounts["mounts"],
        json!([{ "what": "everything", "at": there, "state": "on its way" }])
    );
    let everything = json!({ "what": "everything" });
    assert_eq!(call("unmount", everything).await, done);
    let mounts = call("list_mounts", json!({})).await.expect("lists");
    assert_eq!(mounts["mounts"], json!([]));
    assert!(!at.exists() && !there.exists());
}

/// What can't be taken back is marked, so that assistants ask first.
#[test]
fn every_tool_says_what_it_does() {
    let tools = DriveTools::default().list();
    let mut names: Vec<String> = tools.iter().map(|tool| format!("{tool:?}")).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!((names.len(), all), (41, 41));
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
    take_drops(&page).await;
    for _ in 0..3 {
        page.click("button", "Upload").await;
        page.see("dialog", "Upload").await;
        // A browser reads what is chosen, which a window doesn't.
        page.drop_in(&[&big]).await;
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
    page.click("button", "one@example.org Proton").await;
    page.see("heading", "Can't show this").await;
    // Both say the same without the service, so the first one gets a mark.
    page.until(
        "a mark",
        "(document.querySelector('main [role=alert]').dataset.first = 'yes')",
    )
    .await;
    page.click("button", "two@example.org Proton").await;
    page.until(
        "the other account's page",
        "!document.querySelector('[data-first]') && !!document.querySelector('main [role=alert]')",
    )
    .await;
}
