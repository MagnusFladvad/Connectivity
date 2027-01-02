//! What the window does with other programs, with real files on the Proton test
//! account (`docs/testing.md`). It runs in a browser here, because nothing can
//! press the buttons of a window.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::path::Path;

use app_testkit::{Desk, Page, Scheme, Site, window_opens};
use common::{WINDOW, content, live, soon};
use connectivity::TestService;
use connectivity_drive::described;

/// A desktop whose program for every file keeps it open until there is a file
/// "close".
fn desk(home: &Path) -> Desk {
    let desk = Desk::new(home);
    desk.program(
        "xdg-open",
        "cat \"$1\" > opened.part; mv opened.part opened
        while [ -d . ] && [ ! -e close ]; do sleep .1; done",
    );
    let drive = home.join("connectivity-drive");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_connectivity-drive"), drive)
        .expect("can be found");
    desk
}

/// What is in the file that was opened, once one was.
async fn opened(desk: &Desk) -> String {
    let opened = desk.home.join("opened");
    soon("a file is opened", async || opened.exists()).await;
    let text = std::fs::read_to_string(&opened).expect("reads");
    std::fs::remove_file(opened).expect("forgets");
    text
}

#[tokio::test]
async fn the_window_opens_accounts() {
    let folder = tempfile::tempdir().expect("a folder");
    let service = TestService::start(folder.path());
    let window = desk(&folder.path().join("window"));
    let mut command = window.command(WINDOW);
    command.env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket());
    let site = Site::start(&mut command).await;
    let page = Page::open(site.link(), Scheme::Dark).await;
    page.see("heading", "No accounts yet").await;
    page.check("no accounts, in the window").await;
    page.click("button", "Add an account").await;
    assert_eq!(window.asked("connectivity").await, "");
}

/// The real window, on a screen that nobody sees.
#[tokio::test]
async fn the_window_opens() {
    let folder = tempfile::tempdir().expect("a folder");
    let service = TestService::start(folder.path());
    let program = env!("CARGO_BIN_EXE_connectivity-drive");
    let id = "io.github.magnusfladvad.connectivity.drive";
    window_opens(program, id, service.socket(), folder.path()).await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_window_opens_files_and_their_versions() {
    live(async |s| {
        let file = s.file(&s.folder.id, "notes.txt", "the first text").await;
        let new = s
            .files
            .upload_version(&file.id, content("the second text"))
            .await;
        new.expect("uploads");
        let versions = s.files.versions(&file.id).await.expect("lists");

        let window = desk(&s.local.path().join("window"));
        let site = Site::start(&mut window.command(WINDOW)).await;
        let page = Page::open(site.link(), Scheme::Light).await;
        let account = format!("{} {}", s.account.name, s.account.service.name());
        page.click("button", &account).await;
        page.click("button", &s.folder.name).await;
        page.see("heading", &s.folder.name).await;
        page.see("button", "Upload").await;

        // A press opens a file, and the row says where it is. The program for
        // it ends when there is a file "close".
        page.click("button", "notes.txt").await;
        page.read("On this computer").await;
        assert_eq!(opened(&window).await, "the second text");
        page.check("an open file").await;
        std::fs::write(window.home.join("close"), "").expect("closes");
        page.read("notes.txt is closed, and its copy is deleted from this computer.")
            .await;
        page.gone("progressbar", "Progress of notes.txt").await;

        page.click("button", "More for notes.txt").await;
        page.click("button", "Version history").await;
        let old = &described::version_times(&versions)[1];
        page.click("button", &format!("Open the version of {old}"))
            .await;
        assert_eq!(opened(&window).await, "the first text");
        page.click("button", "Close").await;
        page.click("button", "Settings").await;
        page.click("button", "Open Connectivity").await;
        window.asked("connectivity").await;
    })
    .await;
}
