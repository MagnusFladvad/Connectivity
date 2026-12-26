//! What the window does differently from the web page, with a mail on the
//! Proton test account (`docs/testing.md`). The window's own version of the app
//! runs in a browser here, because nothing can press the buttons of a window.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use app_testkit::{Page, Scheme, Site};
use app_ui::Platform;
use app_ui::web::{Options, Web};
use common::{file, live, soon};
use connectivity_accounts::TestService;
use connectivity_mail::{Backend, Role, Sending, ui};
use tokio::process::Command;

/// Names the folder for the window's own files, for a second run of this
/// program that is the window.
const VARIABLE: &str = "CONNECTIVITY_TEST_WINDOW";

/// Not a test: the others run it, in an environment of its own.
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
    let window = ui::program(Backend::default()).with(Platform::Desktop);
    let web = Web::bind(window, &options, axum::Router::new()).await;
    let web = web.expect("listens");
    println!("\n{}", web.link());
    web.run().await.expect("serves");
}

/// The window's environment. Downloads go to a folder of the test, and nothing
/// opens on the user's desktop.
struct Window {
    home: PathBuf,
}

impl Window {
    fn new(home: &Path) -> Self {
        let config = home.join("config");
        std::fs::create_dir_all(&config).expect("makes");
        let downloads = home.join("Downloads");
        let set = format!("XDG_DOWNLOAD_DIR=\"{}\"\n", downloads.display());
        std::fs::write(config.join("user-dirs.dirs"), set).expect("writes");
        // Programs that only note what they were asked to open.
        for name in ["xdg-open", "connectivity-accounts"] {
            let note = home.join(format!("{name}.asked"));
            let script = format!("#!/bin/sh\necho \"asked: $1\" >'{}'\n", note.display());
            let program = home.join(name);
            std::fs::write(&program, script).expect("writes");
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(program, mode).expect("may run");
        }
        Self {
            home: home.to_owned(),
        }
    }

    fn command(&self) -> Command {
        let path = std::env::var("PATH").expect("a path");
        let mut command = Command::new(std::env::current_exe().expect("this program"));
        command
            .args(["--exact", "be_the_window", "--nocapture"])
            .env(VARIABLE, &self.home)
            .env("PATH", format!("{}:{path}", self.home.display()))
            .env("XDG_CONFIG_HOME", self.home.join("config"))
            .env("XDG_DATA_HOME", self.home.join("data"));
        command
    }

    /// What a program was asked to open, once it was.
    async fn asked(&self, name: &str) -> String {
        let note = self.home.join(format!("{name}.asked"));
        let read = || std::fs::read_to_string(&note).unwrap_or_default();
        soon("the program is asked", async || read().ends_with('\n')).await;
        let asked = read();
        let asked = asked.trim().strip_prefix("asked:").expect("a note");
        asked.trim().to_owned()
    }
}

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
    page.click("button", "Manage accounts").await;
    assert_eq!(window.asked("connectivity-accounts").await, "");
}

/// The real window, on a screen that nobody sees.
#[tokio::test]
async fn the_window_opens() {
    const LOOK: &str = "\"$0\" & for _ in $(seq 100); do \
        xdotool search --name '^Mail$' && kill $! && exit 0; sleep 0.2; done; exit 1";
    let folder = tempfile::tempdir().expect("a folder");
    let service = TestService::start(folder.path());
    let looked = Command::new("xvfb-run")
        .args([
            "-a",
            "sh",
            "-c",
            LOOK,
            env!("CARGO_BIN_EXE_connectivity-mail"),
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
async fn the_window_saves_and_attaches_files() {
    live(async |s| {
        let draft = s.draft("Window", "Save me");
        let id = s.save(&draft).await;
        let plan = file("plan.txt", b"the plan");
        s.mail.add_file(&id, plan).await.expect("adds a file");
        let sent = s.mail.send(&id, &draft, &Sending::default()).await;
        sent.expect("sends");
        let mail = s.arrived(&draft.subject).await;

        let window = Window::new(&s.local.path().join("window"));
        let downloads = window.home.join("Downloads");
        let site = Site::start(&mut window.command()).await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.write("searchbox", "Search mail in all accounts", &s.word)
            .await;
        page.see("heading", "Search results").await;
        let open = format!(
            "(() => {{ const found = [...document.querySelectorAll('main button')]
                .find((one) => one.innerText.includes('{}'));
                found?.click(); return found; }})()",
            mail.subject
        );
        page.until("the mail is found", &open).await;
        page.read("Save me").await;
        page.check("a mail, in the window").await;
        page.click("button", "Download").await;
        page.see("dialog", "Saved").await;
        page.click("button", "Open folder").await;
        assert_eq!(window.asked("xdg-open").await, downloads.to_string_lossy());
        let saved = std::fs::read(downloads.join("plan.txt"));
        assert_eq!(saved.expect("is saved"), b"the plan");
        for (entry, ending) in [("Download headers", "txt"), ("Download message", "eml")] {
            page.click("button", "More actions").await;
            page.click("button", entry).await;
            page.see("dialog", "Saved").await;
            page.click("button", "Close").await;
            let saved = downloads.join(format!("{}.{ending}", mail.subject));
            let saved = std::fs::read_to_string(saved).expect("is saved");
            assert!(saved.contains("Subject:"), "{entry}");
        }

        // A window takes files from this computer itself.
        page.click("button", "New message").await;
        page.write("textbox", "Subject", &s.named("Attached")).await;
        page.click("button", "Attach file").await;
        page.see("dialog", "Attach files").await;
        page.click("button", "Cancel").await;
        page.click("button", "Close").await;
        page.click("button", "Manage accounts").await;
        window.asked("connectivity-accounts").await;
        assert!(s.find(Role::Inbox, &mail.subject).await.is_some());
    })
    .await;
}
