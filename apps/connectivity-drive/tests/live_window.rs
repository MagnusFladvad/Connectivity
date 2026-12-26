//! What the window does differently from the web page, with real files on the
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
use common::{content, live, soon};
use connectivity::TestService;
use connectivity_drive::{Backend, ui};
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
        for name in ["xdg-open", "connectivity"] {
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
    assert_eq!(window.asked("connectivity").await, "");
}

/// The real window, on a screen that nobody sees.
#[tokio::test]
async fn the_window_opens() {
    const LOOK: &str = "\"$0\" & for _ in $(seq 100); do \
        xdotool search --class '^io.github.magnusfladvad.connectivity.drive$' && kill $! && exit 0; sleep 0.2; done; exit 1";
    let folder = tempfile::tempdir().expect("a folder");
    let service = TestService::start(folder.path());
    let looked = Command::new("xvfb-run")
        .args([
            "-a",
            "sh",
            "-c",
            LOOK,
            env!("CARGO_BIN_EXE_connectivity-drive"),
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
async fn the_window_saves_and_opens_files() {
    live(async |s| {
        let file = s.file(&s.folder.id, "notes.txt", "the first text").await;
        let new = s
            .files
            .upload_version(&file.id, content("the second text"))
            .await;
        new.expect("uploads");
        s.picture("dot.png").await;
        s.file(&s.folder.id, "paper.pdf", "%PDF-1.4").await;

        let window = Window::new(&s.local.path().join("window"));
        let downloads = window.home.join("Downloads");
        let site = Site::start(&mut window.command()).await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", &s.folder.name).await;
        page.see("heading", &s.folder.name).await;

        page.click("button", "notes.txt").await;
        page.read("the second text").await;
        page.click("button", "Download").await;
        page.read("notes.txt is in").await;
        let saved = std::fs::read(downloads.join("notes.txt")).expect("is saved");
        assert_eq!(saved, b"the second text");

        page.click("button", "Open").await;
        page.read("Opened a copy that can only be read.").await;
        let opened = window.asked("xdg-open").await;
        let opened = Path::new(opened.trim());
        assert_eq!(std::fs::read(opened).expect("is there"), b"the second text");
        let mode = opened.metadata().expect("is there").permissions().mode();
        assert_eq!(mode & 0o777, 0o400);

        // A window reads pictures itself; it has no address for them.
        page.click("button", "dot.png").await;
        let shown = "document.querySelector('.preview img[src^=\"data:\"]')?.naturalWidth === 1";
        page.until("the picture", shown).await;
        page.click("button", "paper.pdf").await;
        page.read("Open it to see it in the program you use for it.")
            .await;

        // Several at once, next to what is there already.
        page.click("checkbox", "Select all").await;
        page.see("heading", "3 items selected").await;
        page.click("button", "Download").await;
        let saved = |name: &str| std::fs::read(downloads.join(name));
        soon("all are saved", async || {
            saved("notes (2).txt").is_ok() && saved("dot.png").is_ok() && saved("paper.pdf").is_ok()
        })
        .await;
        page.click("button", "Transfers").await;
        let place = downloads.join("dot.png");
        page.read(&place.to_string_lossy()).await;
        page.click("button", "Manage accounts").await;
        window.asked("connectivity").await;

        page.click("button", "My files").await;
        page.click("button", &s.folder.name).await;
        page.click("button", "notes.txt").await;
        page.click("button", "More").await;
        page.click("button", "Version history").await;
        page.see("button", "Restore version").await;
        page.click("button", "Preview").await;
        page.read("the second text").await;
        page.click("button", "Download").await;
        soon("the version is saved", async || {
            saved("notes (3).txt").is_ok()
        })
        .await;
    })
    .await;
}
