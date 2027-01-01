//! What the window does differently from the web page: it opens the other apps.
//! The window's own version of the app runs in a browser here, because nothing
//! can press the buttons of a window.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use app_testkit::{Page, Scheme, Site};
use app_ui::Platform;
use app_ui::web::{Options, Web};
use connectivity::{TestService, ui};
use tokio::process::Command;

/// Names the folder for the window's own files, for a second run of this
/// program that is the window.
const VARIABLE: &str = "CONNECTIVITY_TEST_WINDOW";

/// Not a test: the other runs it, in an environment of its own.
#[tokio::test]
async fn be_the_window() {
    let Some(folder) = std::env::var_os(VARIABLE) else {
        return;
    };
    let options = Options {
        address: ([127, 0, 0, 1], 0).into(),
        public: None,
        key_file: Path::new(&folder).join("key"),
    };
    let window = ui::program().with(Platform::Desktop);
    let web = Web::bind(window, &options, axum::Router::new()).await;
    let web = web.expect("listens");
    println!("\n{}", web.link());
    web.run().await.expect("serves");
}

/// Waits until the made-up Drive says that it was opened.
async fn is_opened(note: &Path) {
    let opened = async {
        while !note.exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let opened = tokio::time::timeout(Duration::from_secs(20), opened).await;
    opened.expect("Drive is opened");
    std::fs::remove_file(note).expect("removes");
}

#[tokio::test]
async fn the_claude_app_is_connected_from_the_settings() {
    let folder = tempfile::tempdir().expect("a folder");
    let home = folder.path();
    let service = TestService::start(home);
    for name in ["connectivity", "connectivity-drive"] {
        std::fs::write(home.join(name), "").expect("writes");
    }
    let claude = home.join("Claude");
    std::fs::create_dir(&claude).expect("a folder");
    let file = claude.join("claude_desktop_config.json");
    std::fs::write(&file, r#"{"preferences":{"a":1}}"#).expect("writes");
    let site = Site::start(
        Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "be_the_window", "--nocapture"])
            .env(VARIABLE, home)
            .env("PATH", home)
            .env("XDG_CONFIG_HOME", home)
            .env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket()),
    )
    .await;
    let read = || -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(&file).expect("reads")).expect("JSON")
    };

    let page = Page::open(site.link(), Scheme::Dark).await;
    page.click("button", "Settings").await;
    page.read("Not added").await;
    page.check("the settings of the window").await;
    page.click("button", "Add to the Claude app").await;
    page.see("dialog", "Add to the Claude app?").await;
    page.read("what is in Drive").await;
    page.check("before adding to the Claude app").await;
    page.click("button", "Cancel").await;
    page.gone("dialog", "Add to the Claude app?").await;
    assert!(read().get("mcpServers").is_none(), "nothing is added yet");

    page.click("button", "Add to the Claude app").await;
    page.click("button", "Add").await;
    page.read("Added, with Connectivity and Drive").await;
    let servers = &read()["mcpServers"];
    assert_eq!(
        servers["connectivity-drive"]["command"].as_str(),
        home.join("connectivity-drive").to_str()
    );
    assert_eq!(read()["preferences"]["a"], 1, "the rest stays");

    page.click("button", "Remove from the Claude app").await;
    page.read("Not added").await;
    assert_eq!(read()["mcpServers"], serde_json::json!({}));
}

#[tokio::test]
async fn an_app_opens_from_the_start_page_and_from_an_account() {
    let folder = tempfile::tempdir().expect("a folder");
    let home = folder.path();
    TestService::add_account(home, "someone@example.org").await;
    let service = TestService::start(home);
    // The only app that is installed: it notes that it was opened.
    let note = home.join("opened");
    let program = home.join("connectivity-drive");
    let script = format!("#!/bin/sh\n: >'{}'\n", note.display());
    std::fs::write(&program, script).expect("writes");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("may run");
    let site = Site::start(
        Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "be_the_window", "--nocapture"])
            .env(VARIABLE, home)
            .env("PATH", home)
            .env("XDG_CONFIG_HOME", home)
            .env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket()),
    )
    .await;

    let page = Page::open(site.link(), Scheme::Light).await;
    page.see("heading", "Your apps").await;
    page.see("heading", "More apps").await;
    assert!(!page.has("button", "Open Mail").await, "it isn't installed");
    page.check("the start page of the window").await;
    page.click("button", "Open Drive").await;
    is_opened(&note).await;
    page.click("button", "Manage someone@example.org").await;
    page.see("heading", "Apps that may use this account").await;
    page.check("an account in the window").await;
    page.click("button", "Open Drive").await;
    is_opened(&note).await;

    // Removed while the window is open: it says so.
    page.see("button", "Open Drive").await;
    std::fs::remove_file(&program).expect("removes");
    page.click("button", "Open Drive").await;
    page.read("Drive is not installed on this computer.").await;
}
