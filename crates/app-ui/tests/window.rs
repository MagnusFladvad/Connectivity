//! What only a real window can show: a link in it opens in the user's browser.
//! It runs on a screen that nobody sees, and the browser is a program that only
//! notes what it was asked to open.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;

use app_testkit::on_wayland;
use app_ui::Program;
use app_ui::parts::LinkButton;
use dioxus::prelude::*;

/// Set in the second run of this program, which is the window.
const VARIABLE: &str = "CONNECTIVITY_TEST_WINDOW";
const PAGE: &str = "https://example.org/puzzle?methods=captcha&token=a%2Fb";

fn root() -> Element {
    use_effect(|| {
        document::eval("setTimeout(() => document.querySelector('a').click(), 500)");
    });
    rsx! {
        LinkButton { label: "Open the page", href: PAGE }
    }
}

/// Waits until something was opened. The page clicks its link itself: the
/// desktop of the test has no pointer, and which widget has the keyboard
/// differs between versions of the libraries.
const WAIT: &str = "\"$1\" >&2 & window=$!; for _ in $(seq 300); do \
    [ -s \"$NOTE\" ] && kill $window && exit 0; sleep 0.2; done; \
    swaymsg -t get_tree | grep app_id; kill $window; exit 1";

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
    let path = format!("{}:{path}", folder.path().display());
    let variables = [
        (VARIABLE, OsStr::new("1")),
        ("NOTE", note.as_os_str()),
        ("PATH", OsStr::new(&path)),
        ("XDG_DATA_HOME", folder.path().as_os_str()),
        ("XDG_CONFIG_HOME", folder.path().as_os_str()),
        ("BROWSER", OsStr::new("")),
    ];
    let this = std::env::current_exe().expect("this program");
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let Some(clicked) = runtime.block_on(on_wayland(WAIT, &this, &variables)) else {
        return;
    };
    clicked.unwrap_or_else(|errors| panic!("nothing opened: {errors}"));
    let opened = std::fs::read_to_string(note).expect("a note");
    assert_eq!(opened.trim(), PAGE);
    println!("a link opens in the browser: ok");
}
