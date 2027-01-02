//! Every shared part of `app-ui` on one page, as an app would use them: in
//! light and dark, at every size, and with the keyboard.

use std::os::unix::fs::PermissionsExt;

use app_testkit::{Alone, Page, SIZES, Scheme, Site, show};
use app_ui::parts::{
    AccountTag, Button, Check, Choice, Dialog, Frame, Icon, Line, LinkButton, Look, Mark, Menu,
    MenuEntry, Notice, Progress, Row, Search, Section, SideAccount, SideEntry, Status, StatusMark,
    Switch, TextField, TitleBar, Views, letters,
};
use app_ui::{Program, use_platform};
use dioxus::prelude::*;

const LINK: &str = "https://example.org/a?b=c";
const APP: Alone = Alone { test: "be_the_app" };

fn program() -> Program {
    Program::new("Parts", "org.example.parts", Root)
}

#[component]
fn Root() -> Element {
    let platform = use_platform();
    let mut page = use_signal(|| "list");
    let mut asking = use_signal(|| false);
    let mut said = use_signal(String::new);
    let mut view = use_signal(|| "week".to_owned());
    let mut on = use_signal(|| false);
    let mut open = use_signal(|| true);
    let names = ["Anna", "anna.with.a.very.long.name@mail.example"];
    let marks = letters(&names);
    let dialog = asking().then(|| {
        rsx! {
            Dialog {
                title: "Delete for good?",
                onclose: move |()| asking.set(false),
                actions: rsx! {
                    Button { label: "Cancel", onclick: move |()| asking.set(false) }
                    Button {
                        label: "Delete",
                        look: Look::Danger,
                        onclick: move |()| {
                            asking.set(false);
                            said.set("It is deleted.".to_owned());
                        },
                    }
                },
                p { "It can't be brought back." }
                TextField { label: "Password", kind: "password", value: "", error: "That is not right.", oninput: |_| {} }
            }
        }
    });
    rsx! {
        Frame {
            title: "Parts",
            icon: Icon::Grid,
            search: rsx! { Search { label: "Search parts", value: "", oninput: |_| {} } },
            actions: rsx! {
                Button { label: "New part", look: Look::Primary, icon: Icon::Add, onclick: |()| {} }
                Button {
                    label: "Settings",
                    icon: Icon::Settings,
                    current: page() == "settings",
                    onclick: move |()| page.set("settings"),
                }
            },
            side: rsx! {
                ul {
                    SideEntry {
                        label: "All parts",
                        icon: Icon::List,
                        count: 3,
                        current: page() == "list",
                        onclick: move |()| page.set("list"),
                    }
                }
                div { class: "heading",
                    h2 { "Accounts" }
                    Button { label: "Add an account", look: Look::Bare, icon: Icon::Add, icon_only: true, onclick: |()| {} }
                }
                SideAccount {
                    name: names[0],
                    mark: marks[0].clone(),
                    service: "Service 1",
                    badge: "Stopped",
                    open: open(),
                    ontoggle: move |()| open.set(!open()),
                    div { style: "padding-left: 1.1rem",
                        Check { label: "A place", checked: on(), onchange: move |is| on.set(is) }
                    }
                }
                ul {
                    SideEntry {
                        label: names[1],
                        mark: marks[1].clone(),
                        service: "Service 2",
                        end: rsx! { StatusMark { status: Status::Paused } },
                        current: false,
                        onclick: |()| {},
                    }
                }
            },
            place: page(),
            dialog,
            said: said(),
            if page() == "settings" {
                TitleBar { title: "Settings" }
                Section { title: "In every app",
                    Choice {
                        label: "Light or dark",
                        options: vec![("a".to_owned(), "Same as the computer".to_owned())],
                        chosen: "a",
                        onchange: |_| {},
                    }
                    Switch {
                        label: "Notices",
                        icon: Icon::Grid,
                        hint: "When an account is paused, or a service has signed you out",
                        on: on(),
                        onchange: move |is| on.set(is),
                    }
                }
                Section { title: "Only in this app",
                    Line { label: "Version", value: "1.0" }
                    Line { label: "A name that is rather long for its column", value: "anna.with.a.very.long.name@mail.example" }
                    Line { label: "Parts",
                        div { class: "buttons",
                            Button { label: "Refresh", onclick: |()| {} }
                            Button { label: "Delete", look: Look::Danger, onclick: move |()| asking.set(true) }
                        }
                    }
                }
            } else {
                TitleBar { title: "All parts",
                    Views {
                        label: "View",
                        options: ["day", "week", "month"].map(|one| (one.to_owned(), one.to_owned())).to_vec(),
                        chosen: view(),
                        onchange: move |value| view.set(value),
                    }
                    Menu { label: "More",
                        MenuEntry { label: "Rename" }
                        MenuEntry { label: "Delete", danger: true, onclick: move |()| asking.set(true) }
                    }
                }
                Notice { title: "Anna is paused",
                    p { "Nothing is sent or fetched for this account until you resume it." }
                    Button { label: "Resume", onclick: |()| {} }
                }
                Notice { title: "That did not work", danger: true,
                    p { "There is no connection." }
                    div { class: "buttons",
                        LinkButton { label: "Open the page", href: LINK }
                        Button { label: "Sign in", onclick: move |()| { let _ = platform.open(LINK); } }
                    }
                }
                for (at , status) in [
                    Status::Online, Status::Waiting, Status::Going(34), Status::Here, Status::Paused, Status::Failed,
                ].into_iter().enumerate() {
                    Row {
                        key: "{at}",
                        name: "Part {at}",
                        about: "Seen yesterday",
                        mark: rsx! { Mark { letters: marks[at % 2].clone() } },
                        end: rsx! {
                            StatusMark { status }
                            AccountTag { letters: marks[at % 2].clone(), name: names[at % 2] }
                        },
                        current: at == 3,
                        onclick: |()| {},
                    }
                }
                Progress { label: "Sent", done: 1, all: 3 }
            }
        }
    }
}

/// Not a test: [`APP`] runs it.
#[tokio::test]
async fn be_the_app() {
    APP.run(program).await;
}

async fn look(page: &Page, name: &str) {
    if let Some(folder) = std::env::var_os("CONNECTIVITY_PICTURES") {
        for (width, height) in SIZES {
            page.resize(width, height).await;
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let file = std::path::Path::new(&folder).join(format!("{name}-{width}.png"));
            std::fs::write(file, page.picture().await).expect("the picture is stored");
        }
        page.resize(1440, 860).await;
    }
    page.check(name).await;
}

async fn walk(scheme: Scheme) {
    let folder = tempfile::tempdir().expect("a folder");
    let page = Page::open(&show(program(), folder.path()).await, scheme).await;
    let name = |name: &str| format!("parts-{scheme:?}-{name}").to_lowercase();
    page.see("heading", "All parts").await;
    look(&page, &name("list")).await;
    page.click("button", "More").await;
    look(&page, &name("menu")).await;
    page.click("button", "Delete").await;
    page.see("dialog", "Delete for good?").await;
    look(&page, &name("question")).await;
    page.click("button", "Delete").await;
    page.read("It is deleted.").await;
    look(&page, &name("message")).await;
    page.click("button", "Settings").await;
    page.see("heading", "In every app").await;
    page.click("switch", "Notices").await;
    look(&page, &name("settings")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_parts_fit_in_light() {
    walk(Scheme::Light).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_parts_fit_in_the_dark() {
    walk(Scheme::Dark).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_side_folds_away_in_a_narrow_window() {
    let folder = tempfile::tempdir().expect("a folder");
    let page = Page::open(&show(program(), folder.path()).await, Scheme::Light).await;
    page.see("button", "All parts 3").await;
    page.resize(420, 760).await;
    page.gone("button", "All parts 3").await;
    page.click("button", "Menu").await;
    look(&page, "parts-side").await;
    page.resize(420, 760).await;
    // Escape puts it away, and the focus is where it was.
    page.focus("button", "All parts 3").await;
    page.press("Escape").await;
    page.gone("button", "All parts 3").await;
    page.focused("Menu").await;
    // Folding an account leaves it there, going to a page doesn't.
    page.click("button", "Menu").await;
    page.click("button", "Anna Service 1 Stopped").await;
    page.click("button", "All parts 3").await;
    page.gone("button", "All parts 3").await;
    page.resize(1440, 860).await;
    page.see("button", "All parts 3").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_no_browser_opens_is_shown_as_a_link() {
    let folder = tempfile::tempdir().expect("a folder");
    let program = folder.path().join("xdg-open");
    // What xdg-open answers when it finds no browser.
    std::fs::write(&program, "#!/bin/sh\nexit 3\n").expect("writes");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("may run");
    let path = std::env::var("PATH").expect("a path");
    let mut command = APP.command(folder.path());
    command.env("PATH", format!("{}:{path}", folder.path().display()));
    let site = Site::start(&mut command).await;
    let page = Page::open(site.link(), Scheme::Light).await;
    // Not with the link: a browser also follows that itself, in another tab.
    page.click("button", "Sign in").await;
    page.see("heading", "No browser opened").await;
    page.read(LINK).await;
    page.click("button", "Close").await;
    page.gone("heading", "No browser opened").await;
}
