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
use connectivity_drive::{Backend, described, ui};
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

/// The window's environment. Nothing opens on the user's desktop.
struct Window {
    home: PathBuf,
}

impl Window {
    fn new(home: &Path) -> Self {
        let config = home.join("config");
        std::fs::create_dir_all(&config).expect("makes");
        // Programs that only note what they were asked to open.
        // The one that opens files keeps them open until there is a "close".
        for (name, does) in [
            ("connectivity", "echo \"asked: $1\" > connectivity.asked"),
            (
                "xdg-open",
                "cat \"$1\" > opened.part; mv opened.part opened
                while [ -d . ] && [ ! -e close ]; do sleep .1; done",
            ),
        ] {
            let script = format!("#!/bin/sh\ncd '{}'\n{does}\n", home.display());
            let program = home.join(name);
            std::fs::write(&program, script).expect("writes");
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(program, mode).expect("may run");
        }
        let drive = home.join("connectivity-drive");
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_connectivity-drive"), drive)
            .expect("can be found");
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

    /// What is in the file that was opened, once one was.
    async fn opened(&self) -> String {
        let opened = self.home.join("opened");
        soon("a file is opened", async || opened.exists()).await;
        let text = std::fs::read_to_string(&opened).expect("reads");
        std::fs::remove_file(opened).expect("forgets");
        text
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
async fn the_window_opens_files_and_their_versions() {
    live(async |s| {
        let file = s.file(&s.folder.id, "notes.txt", "the first text").await;
        let new = s
            .files
            .upload_version(&file.id, content("the second text"))
            .await;
        new.expect("uploads");
        let versions = s.files.versions(&file.id).await.expect("lists");

        let window = Window::new(&s.local.path().join("window"));
        let site = Site::start(&mut window.command()).await;
        let page = Page::open(site.link(), Scheme::Light).await;
        let account = format!("{}, {}", s.account.name, s.account.service.name());
        page.click("button", &account).await;
        page.click("button", &s.folder.name).await;
        page.see("heading", &s.folder.name).await;
        page.see("button", "Upload").await;
        page.gone("link", "Download").await;

        // A press opens a file, and the row says where it is. The program for
        // it ends when there is a file "close".
        page.click("button", "notes.txt").await;
        page.read("On this computer").await;
        assert_eq!(window.opened().await, "the second text");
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
        assert_eq!(window.opened().await, "the first text");
        page.click("button", "Close").await;
        page.click("button", "Settings").await;
        page.click("button", "Manage accounts").await;
        window.asked("connectivity").await;
    })
    .await;
}
