//! The pages with real files, in a real browser, on the Proton test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use app_testkit::{Page, Scheme, Site};
use common::{Live, live};
use tokio::process::Command;

async fn open(s: &Live, scheme: Scheme) -> (Site, Page) {
    let site = Site::start(
        Command::new(env!("CARGO_BIN_EXE_connectivity-drive"))
            .args(["web", "--address", "127.0.0.1:0"])
            .env("XDG_DATA_HOME", s.local.path()),
    )
    .await;
    let page = Page::open(site.link(), scheme).await;
    page.resize(1440, 900).await;
    // Another account may be the default one.
    page.see("heading", "My files").await;
    if page.has("button", &s.account.name).await {
        page.click("button", &s.account.name).await;
    }
    page.click("button", &s.folder.name).await;
    page.see("heading", &s.folder.name).await;
    (site, page)
}

/// Keeps a picture for a person to look at, if a folder for them is named.
async fn keep(page: &Page, name: &str) {
    if let Some(folder) = std::env::var_os("CONNECTIVITY_PICTURES") {
        let file = std::path::PathBuf::from(folder).join(format!("{name}.png"));
        std::fs::write(file, page.picture().await).expect("the picture is stored");
    }
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_are_shown_renamed_and_deleted() {
    live(async |s| {
        s.files
            .create_folder(&s.folder.id, "Pictures")
            .await
            .expect("makes");
        s.file(&s.folder.id, "notes.txt", "What is in the notes")
            .await;
        let (_site, page) = open(s, Scheme::Light).await;
        page.see("button", "notes.txt").await;
        page.check("a folder").await;
        page.click("button", "notes.txt").await;
        page.read("What is in the notes").await;
        page.check("a file").await;
        keep(&page, "file-light").await;

        page.click("button", "More").await;
        page.see("button", "Rename").await;
        page.check("the menu").await;
        keep(&page, "menu-light").await;
        page.press("Escape").await;
        page.gone("button", "Rename").await;
        page.click("button", "More").await;
        page.click("button", "Rename").await;
        page.see("dialog", "Rename").await;
        page.check("renaming").await;
        page.write("textbox", "New name", "plan.txt").await;
        page.press("Enter").await;
        page.see("button", "plan.txt").await;

        page.click("button", "Grid").await;
        page.check("the grid").await;
        page.click("button", "List").await;
        page.click("button", "More").await;
        page.click("button", "Move to folder").await;
        page.see("dialog", "Move plan.txt").await;
        page.check("moving").await;
        page.click("button", "Cancel").await;
        page.click("button", "More").await;
        page.click("button", "Delete").await;
        page.gone("button", "plan.txt").await;
        assert_eq!(s.names(&s.folder.id).await, ["Pictures"]);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_file_is_uploaded_from_the_browser() {
    live(async |s| {
        let file = s.write("from browser.txt", b"sent");
        let (_site, page) = open(s, Scheme::Dark).await;
        page.click("button", "Upload").await;
        page.see("dialog", "Upload").await;
        page.check("uploading").await;
        keep(&page, "upload-dark").await;
        page.choose("upload-files", &file).await;
        page.click("button", "Start upload").await;
        page.see("button", "from browser.txt").await;
        page.click("button", "from browser.txt").await;
        page.read("sent").await;
        keep(&page, "file-dark").await;
        page.click("button", "Transfers").await;
        page.see("heading", "from browser.txt").await;
        page.check("transfers").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_link_is_made_and_versions_are_shown() {
    live(async |s| {
        let file = s.file(&s.folder.id, "notes.txt", "first").await;
        let second = s
            .files
            .upload_version(&file.id, common::content("second"))
            .await;
        second.expect("uploads");
        let (_site, page) = open(s, Scheme::Light).await;
        page.click("button", "notes.txt").await;
        page.click("button", "Share").await;
        page.see("heading", "Share notes.txt").await;
        page.click("switch", "Anyone with the link").await;
        page.see("button", "Copy link").await;
        page.check("sharing").await;
        keep(&page, "share-light").await;
        page.click("button", "Stop sharing").await;
        page.see("dialog", "Stop sharing notes.txt?").await;
        page.check("stopping").await;
        page.press("Escape").await;
        page.click("switch", "Anyone with the link").await;
        page.gone("button", "Copy link").await;

        page.click("button", "Go back").await;
        page.click("button", "notes.txt").await;
        page.click("button", "More").await;
        page.click("button", "Version history").await;
        page.see("heading", "Version history: notes.txt").await;
        page.check("versions").await;
        keep(&page, "versions-light").await;
        page.click("button", "Restore version").await;
        page.read("Restored.").await;
    })
    .await;
}
