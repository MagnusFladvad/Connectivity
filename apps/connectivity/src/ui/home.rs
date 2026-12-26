//! The start page: the apps and the accounts (sketch connectivity-1). It shows
//! nothing of what is in them.

use account_guard::State;
use accounts_client::{AccountInfo, App, Service, names};
use app_ui::parts::{Button, Card, Icon, Look, Picture, Weight};
use app_ui::{Platform, use_platform};
use dioxus::prelude::*;

use super::{Page, Question, Shared};

/// An app's picture.
pub(super) fn picture(app: App) -> Icon {
    match app {
        App::Accounts => Icon::Person,
        App::Mail => Icon::Mail,
        App::Calendar => Icon::Calendar,
        App::Drive => Icon::Folder,
    }
}

/// The apps an account is used in now.
pub(super) fn used_in(account: &AccountInfo) -> impl Iterator<Item = App> {
    App::USERS
        .iter()
        .copied()
        .filter(|app| account.apps.contains(app) && account.is_signed_in_for(*app))
}

/// Where an account is: its service, and its address unless that is its name.
pub(super) fn at(account: &AccountInfo) -> String {
    if account.name == account.email {
        account.service.name().to_owned()
    } else {
        format!("{}, {}", account.service.name(), account.email)
    }
}

/// An account's state, short enough for a row.
fn short_state(state: State) -> &'static str {
    match state {
        State::Active => "Signed in",
        State::SignIn => "Sign in again",
        State::Paused { .. } => "Paused",
    }
}

#[component]
pub fn Home(wanted: String) -> Element {
    let shared = Shared::use_it();
    let on_the_web = use_platform() == Platform::Web;
    let accounts = (shared.accounts)();
    if (shared.client)().is_none() {
        return rsx! {
            div { class: "page", role: "status", p { "Starting…" } }
        };
    }
    let wanted = wanted.trim().to_lowercase();
    let fits = |text: &str| text.to_lowercase().contains(&wanted);
    let apps = App::USERS.iter().copied().filter(|app| fits(app.name()));
    let (installed, absent): (Vec<App>, Vec<App>) = apps.partition(|app| app.find().is_some());
    let several = accounts.len() > 1;
    let found: Vec<AccountInfo> = accounts
        .iter()
        .filter(|account| {
            fits(&account.name) || fits(&account.email) || fits(account.service.name())
        })
        .cloned()
        .collect();
    let nothing = installed.is_empty() && absent.is_empty() && found.is_empty();
    rsx! {
        div { class: "page",
            if nothing {
                p { class: "quiet", role: "status", "No app or account has that in its name." }
            }
            if accounts.is_empty() && wanted.is_empty() {
                h2 { "Sign in once, for every app" }
                Card { title: "No accounts yet", weight: Weight::Strong,
                    p { "Add an account here, and all your Connectivity apps can use it." }
                    div { class: "buttons",
                        Button {
                            label: "Add your first account",
                            look: Look::Primary,
                            icon: Icon::Add,
                            onclick: move |()| shared.go(Page::add(Service::ALL[0])),
                        }
                    }
                }
            }
            if !installed.is_empty() {
                h2 { "Your apps" }
                ul { class: "tiles",
                    for app in installed {
                        Tile {
                            key: "{app:?}",
                            app,
                            accounts: accounts.iter().filter(|a| used_in(a).any(|used| used == app)).count(),
                        }
                    }
                }
                if on_the_web {
                    p { class: "quiet", "The apps open on the computer that Connectivity runs on." }
                }
            }
            if !absent.is_empty() {
                h2 { "More apps" }
                ul { class: "tiles",
                    for app in absent {
                        li { key: "{app:?}", class: "tile absent",
                            Name { app, note: "Not on this computer yet" }
                        }
                    }
                }
                p { class: "quiet", "New apps come by themselves when you update your computer." }
            }
            if !found.is_empty() {
                h2 { "Your accounts" }
                ul { class: "rows",
                    for account in found {
                        Row { key: "{account.id}", account }
                    }
                }
                p { class: "quiet", "Only an app shows what is in it. This page does not read your mail, events or files." }
                if several {
                    div { class: "buttons",
                        Button {
                            label: "Sign out of all accounts",
                            look: Look::Danger,
                            onclick: move |()| shared.ask(Question::SignOutOfAll),
                        }
                    }
                }
            }
        }
    }
}

/// An app that is installed.
#[component]
fn Tile(app: App, accounts: usize) -> Element {
    let shared = Shared::use_it();
    let note = match accounts {
        0 => "No accounts".to_owned(),
        1 => "1 account".to_owned(),
        more => format!("{more} accounts"),
    };
    rsx! {
        li { class: "tile",
            Name { app, note }
            if use_platform() == Platform::Desktop {
                Button {
                    label: "Open",
                    about: app.name(),
                    look: Look::Primary,
                    onclick: move |()| shared.open(app),
                }
            }
        }
    }
}

#[component]
fn Name(app: App, note: String) -> Element {
    rsx! {
        div { class: "name",
            span { class: "sign", Picture { icon: picture(app) } }
            div {
                h3 { "{app.name()}" }
                p { class: "quiet", "{note}" }
            }
        }
    }
}

/// An account, and the way to its page.
#[component]
fn Row(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let apps = names(used_in(&account));
    let sign_in = account.state == State::SignIn;
    rsx! {
        li {
            div {
                h3 { "{account.name}" }
                p { class: "quiet", "{at(&account)}" }
            }
            div { if apps.is_empty() { "No apps" } else { "{apps}" } }
            div { "{short_state(account.state)}" }
            div { class: "buttons",
                if sign_in {
                    Button {
                        label: "Sign in",
                        about: "to {account.name}",
                        look: Look::Primary,
                        onclick: {
                            let page = Page::again(&account);
                            move |()| shared.go(page.clone())
                        },
                    }
                }
                Button {
                    label: "Manage",
                    about: account.name.clone(),
                    onclick: move |()| shared.go(Page::Account(id.clone())),
                }
            }
        }
    }
}
