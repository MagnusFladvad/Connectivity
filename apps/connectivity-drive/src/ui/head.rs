//! The top of a page with files: where it is, and what can be done there.

use accounts_client::Service;
use app_ui::parts::{Button, Icon, LinkButton, Look, Picture};
use dioxus::prelude::*;

use super::choosing::{can_rule, spot_of};
use super::{Here, Page, Question, Shared, load, menu};
use crate::Kind;
use crate::services::website;

/// Where the list is and how it is shown, or what can be done with what is
/// ticked.
#[component]
pub(super) fn Head(
    /// The way to this page: names, and the pages they lead to.
    crumbs: Vec<(String, Option<Page>)>,
    #[props(default)] in_trash: bool,
    /// Whether it can be shown as a list and as tiles.
    #[props(default)]
    has_looks: bool,
) -> Element {
    let shared = Shared::use_it();
    let ticked = shared.ticked.read().clone();
    rsx! {
        div { class: "title",
            if ticked.is_empty() {
                Crumbs { crumbs }
                Tools { has_looks }
            } else {
                Several { ticked, in_trash }
            }
        }
    }
}

#[component]
fn Crumbs(crumbs: Vec<(String, Option<Page>)>) -> Element {
    let shared = Shared::use_it();
    rsx! {
        nav { "aria-label": "Path",
            ol { class: "crumbs",
                for (at , (name , page)) in crumbs.into_iter().enumerate() {
                    li { key: "{at}",
                        if let Some(page) = page {
                            button { r#type: "button", onclick: move |_| shared.go(page.clone()), "{name}" }
                        } else {
                            h2 { "aria-current": "page", "{name}" }
                        }
                    }
                }
            }
        }
    }
}

/// The page at the service for what is shown here, if it is one service's.
fn website_here(shared: Shared) -> Option<String> {
    if let Some(folder) = &*shared.folder.read()
        && let Some(page) = load::web_page(shared, folder)
    {
        return Some(page);
    }
    let here = shared.account_here().map(|account| account.service);
    let accounts = shared.accounts.read();
    let mut services: Vec<Service> = accounts.iter().map(|account| account.service).collect();
    services.dedup();
    let one = match services.as_slice() {
        [one] => Some(*one),
        _ => None,
    };
    Some(website(here.or(one)?).to_owned())
}

/// What can be done on every page with files. Where there is little room, only
/// the pictures show.
#[component]
fn Tools(has_looks: bool) -> Element {
    let mut shared = Shared::use_it();
    let tiles = (shared.tiles)();
    rsx! {
        div { class: "tools",
            Button {
                label: "New folder",
                look: Look::Bare,
                icon: Icon::Folder,
                onclick: move |()| shared.ask(Question::NewFolder),
            }
            if let Some(href) = website_here(shared) {
                LinkButton { label: "Open in browser", look: Look::Bare, href }
            }
            Button {
                label: "Refresh",
                look: Look::Bare,
                icon: Icon::Refresh,
                onclick: move |()| shared.refresh(),
            }
            if has_looks {
                div { class: "views", role: "group", "aria-label": "Show as",
                    for (name , icon , on) in [("List", Icon::List, !tiles), ("Grid", Icon::Grid, tiles)] {
                        button {
                            key: "{name}",
                            class: "button",
                            r#type: "button",
                            title: "{name}",
                            "aria-pressed": if on { "true" } else { "false" },
                            onclick: move |_| shared.tiles.set(name == "Grid"),
                            Picture { icon }
                            span { "{name}" }
                        }
                    }
                }
            }
        }
    }
}

/// What several items can do. Only what all of them can is offered.
#[component]
fn Several(ticked: Vec<Here>, in_trash: bool) -> Element {
    let mut shared = Shared::use_it();
    let count = ticked.len();
    let files = ticked
        .iter()
        .all(|here| matches!(here.item.kind, Kind::File | Kind::Folder));
    let own = ticked.iter().all(|here| here.item.parent.is_some());
    // One handler for each button, which has the items.
    let with = |action: fn(Shared, &[Here])| {
        let ticked = ticked.clone();
        move |()| action(shared, &ticked)
    };
    let rule = {
        let ticked = ticked.clone();
        move |()| {
            let items: Vec<_> = ticked
                .iter()
                .filter(|here| can_rule(here))
                .map(|here| (spot_of(here), here.item.name.clone()))
                .collect();
            if items.is_empty() {
                shared.say("An online document has no download rule.");
            } else {
                shared.ask(Question::Rule(items));
            }
        }
    };
    rsx! {
        strong { class: "push", role: "status", "{count} selected" }
        if in_trash {
            Button { label: "Restore", icon: Icon::Restore, onclick: with(menu::restore) }
            Button {
                label: "Delete forever",
                look: Look::Danger,
                onclick: with(|shared, items| shared.ask(Question::DeleteForever(items.to_vec()))),
            }
        } else {
            if files {
                Button {
                    label: "Copy",
                    onclick: with(|shared, items| shared.ask(Question::Send(items.to_vec(), false))),
                }
            }
            if own {
                Button {
                    label: "Move",
                    onclick: with(|shared, items| shared.ask(Question::Send(items.to_vec(), true))),
                }
            }
            Button { label: "Rule", onclick: rule }
            if own {
                Button { label: "Delete", look: Look::Danger, onclick: with(menu::trash) }
            }
        }
        Button { label: "Clear", look: Look::Bare, onclick: move |()| shared.ticked.set(Vec::new()) }
    }
}
