//! What only a real window can show: a link in it opens in the user's browser.
//! It runs on a screen that nobody sees, and the browser is a program that only
//! notes what it was asked to open.

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use app_ui::Program;
use app_ui::parts::LinkButton;
use dioxus::prelude::*;

/// Set in the second run of this program, which is the window.
const VARIABLE: &str = "CONNECTIVITY_TEST_WINDOW";
const PAGE: &str = "https://example.org/puzzle?methods=captcha&token=a%2Fb";

fn root() -> Element {
    rsx! {
        LinkButton { label: "Open the page", href: PAGE }
    }
}

/// Clicks on the link, the first thing in the window, until something opens.
const CLICK: &str = "\"$0\" & window=$!; for _ in $(seq 100); do sleep 0.2; \
    id=$(xdotool search --class '^org.example.window$' | tail -n 1); \
    [ -n \"$id\" ] && xdotool mousemove --window \"$id\" 60 20 click 1; \
    for _ in 1 2 3 4 5; do [ -s \"$NOTE\" ] && kill $window && exit 0; sleep 0.1; done; done; kill $window; exit 1";

fn main() {
    if std::env::var_os(VARIABLE).is_some() {
        app_ui::desktop::run(&Program::new("Test", "org.example.window", root));
    }
    let folder = tempfile::tempdir().expect("a folder");
    let note = folder.path().join("opened");
    let program = folder.path().join("xdg-open");
    let script = format!("#!/bin/sh\necho \"$1\" >'{}'\n", note.display());
    std::fs::write(&program, script).expect("writes");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("may run");
    let path = std::env::var("PATH").expect("a path");
    let clicked = Command::new("xvfb-run")
        .args(["-a", "sh", "-c", CLICK])
        .arg(std::env::current_exe().expect("this program"))
        .env(VARIABLE, "1")
        .env("NOTE", &note)
        .env("PATH", format!("{}:{path}", folder.path().display()))
        .env("XDG_DATA_HOME", folder.path())
        .env("XDG_CONFIG_HOME", folder.path())
        .env_remove("BROWSER")
        .env_remove("WAYLAND_DISPLAY")
        .output();
    let Ok(clicked) = clicked else {
        eprintln!("NOT TESTED: the window, because there is no xvfb-run");
        return;
    };
    let errors = String::from_utf8_lossy(&clicked.stderr);
    assert!(clicked.status.success(), "nothing opened: {errors}");
    let opened = std::fs::read_to_string(note).expect("a note");
    assert_eq!(opened.trim(), PAGE);
    println!("a link opens in the browser: ok");
}
