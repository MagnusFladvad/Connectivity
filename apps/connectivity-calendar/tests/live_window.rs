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
use tokio::process::Command;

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
    const LOOK: &str = "\"$0\" & for _ in $(seq 100); do \
        xdotool search --class '^io.github.magnusfladvad.connectivity.calendar$' && kill $! && exit 0; sleep 0.2; done; exit 1";
    let folder = tempfile::tempdir().expect("a folder");
    let service = TestService::start(folder.path());
    let looked = Command::new("xvfb-run")
        .args([
            "-a",
            "sh",
            "-c",
            LOOK,
            env!("CARGO_BIN_EXE_connectivity-calendar"),
        ])
        .env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket())
        .env("XDG_DATA_HOME", folder.path())
        .env_remove("WAYLAND_DISPLAY")
        .kill_on_drop(true)
        .output()
        .await;
    let Ok(looked) = looked else {
        eprintln!("NOT TESTED: the window, because there is no xvfb-run");
        return;
    };
    let errors = String::from_utf8_lossy(&looked.stderr);
    assert!(looked.status.success(), "no window: {errors}");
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
        page.click("button", &export).await;
        let saved =
            |name: String| std::fs::read_to_string(window.home.join("Downloads").join(name));
        // The second one doesn't replace the first.
        soon("both are saved", async || {
            saved(format!("{}.ics", s.name())).is_ok()
                && saved(format!("{} (2).ics", s.name())).is_ok()
        })
        .await;
        let text = saved(format!("{}.ics", s.name())).expect("is saved");
        assert!(text.contains("SUMMARY:Dinner"));
        page.click("button", "Open Connectivity").await;
        window.asked("connectivity").await;
    })
    .await;
}
