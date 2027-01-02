//! What the window does with other programs and files, with a calendar on the
//! Proton test account (`docs/testing.md`). It is shown in a browser here,
//! because nothing can press the buttons of a window.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use app_testkit::{Page, Scheme, Site};
use common::{Window, event, live, soon, time};
use connectivity::TestService;

#[tokio::test]
async fn the_window_opens_accounts() {
    let folder = tempfile::tempdir().expect("a folder");
    let service = TestService::start(folder.path());
    let window = Window::new(&folder.path().join("window"));
    let mut command = window.command();
    command.env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket());
    let site = Site::start(&mut command).await;
    let page = Page::open(site.link(), Scheme::Dark).await;
    page.see("heading", "No accounts yet").await;
    page.check("no accounts, in the window").await;
    page.click("button", "Open Connectivity").await;
    assert_eq!(window.asked("connectivity").await, "");
}

/// The real window, on a screen that nobody sees.
#[tokio::test]
async fn the_window_opens() {
    let folder = tempfile::tempdir().expect("a folder");
    let service = TestService::start(folder.path());
    app_testkit::window_opens(
        env!("CARGO_BIN_EXE_connectivity-calendar"),
        "io.github.magnusfladvad.connectivity.calendar",
        service.socket(),
        folder.path(),
    )
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_window_saves_a_calendar() {
    live(async |s| {
        s.add(event(
            "Dinner",
            time("2027-03-05 19:00"),
            time("2027-03-05 21:00"),
        ))
        .await;
        let window = s.window();
        let site = Site::start(&mut window.command()).await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "Settings").await;
        s.unfold(&page, s.name()).await;
        let export = format!("Export {}", s.name());
        page.click("button", &export).await;
        page.read("Saved as ").await;
        let saved =
            |name: String| std::fs::read_to_string(window.home.join("Downloads").join(name));
        // The second one doesn't replace the first. What says that the first
        // is saved can lie over the button for a while, so it's pressed until
        // there is a second.
        soon("both are saved", async || {
            let second = saved(format!("{} (2).ics", s.name())).is_ok();
            if !second {
                page.click("button", &export).await;
            }
            second && saved(format!("{}.ics", s.name())).is_ok()
        })
        .await;
        let text = saved(format!("{}.ics", s.name())).expect("is saved");
        assert!(text.contains("SUMMARY:Dinner"));
        page.click("button", "Open Connectivity").await;
        window.asked("connectivity").await;
    })
    .await;
}
