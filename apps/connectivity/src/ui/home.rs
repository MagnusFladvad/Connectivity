//! The start page: the apps and the accounts (sketch connectivity-1). It shows
//! nothing of what is in them.

use account_guard::State;
use accounts_client::{AccountInfo, App, names};
use app_ui::parts::{Button, Icon, Look, Picture};
use dioxus::prelude::*;

use super::stand_ins::{Mark, Notice, Section, TitleBar};
use super::{Page, Shared, Standing, refresh};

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

#[component]
pub fn Home(wanted: String) -> Element {
    let shared = Shared::use_it();
    let accounts = (shared.accounts)();
    if (shared.client)().is_none() {
        return rsx! {
            p { class: "about", role: "status", "Starting…" }
        };
    }
    let searched = wanted.trim().to_owned();
    let wanted = searched.to_lowercase();
    let fits = |text: &str| text.to_lowercase().contains(&wanted);
    let apps = App::USERS.iter().copied().filter(|app| fits(app.name()));
    let (installed, absent): (Vec<App>, Vec<App>) = apps.partition(|app| app.find().is_some());
    let found: Vec<AccountInfo> = accounts
        .iter()
        .filter(|account| {
            fits(&account.name) || fits(&account.email) || fits(account.service.name())
        })
        .cloned()
        .collect();
    let nothing = installed.is_empty() && absent.is_empty() && found.is_empty();
    // Room for the button in every row, so that the columns stay in line.
    let asks = found.iter().any(|one| one.state == State::SignIn);
    let title = if searched.is_empty() {
        "Home".to_owned()
    } else {
        format!("Search: {searched}")
    };
    rsx! {
        TitleBar { title,
            if !accounts.is_empty() && searched.is_empty() {
                Button {
                    label: "Refresh",
                    look: Look::Bare,
                    icon: Icon::Refresh,
                    icon_only: true,
                    onclick: move |()| refresh(shared),
                }
            }
        }
        if nothing {
            p { class: "about quiet", role: "status", "No app or account has that in its name." }
        }
        if accounts.is_empty() && searched.is_empty() {
            Notice { title: "Sign in once, for every app",
                p { "Add an account here, and all your Connectivity apps can use it." }
                Button {
                    label: "Add your first account",
                    look: Look::Primary,
                    icon: Icon::Add,
                    onclick: move |()| shared.go(Page::Add),
                }
            }
        }
        if !installed.is_empty() {
            Section { title: "Your apps",
                ul {
                    for app in installed {
                        AppRow {
                            key: "{app:?}",
                            app,
                            accounts: accounts.iter().filter(|a| used_in(a).any(|used| used == app)).count(),
                        }
                    }
                }
            }
        }
        if !absent.is_empty() {
            Section { title: "More apps",
                ul {
                    for app in absent {
                        li { key: "{app:?}", class: "entry app-row absent",
                            span { class: "sign", Picture { icon: picture(app) } }
                            div {
                                "{app.name()}"
                                small { "Not on this computer yet" }
                            }
                        }
                    }
                }
                p { class: "about quiet", "New apps come by themselves when you update your computer." }
            }
        }
        if !found.is_empty() {
            Section { title: "Your accounts",
                ul {
                    for account in found {
                        AccountRow { key: "{account.id}", account, asks }
                    }
                }
                p { class: "about quiet", "Only an app shows what is in it. This page does not read your mail, events or files." }
            }
        }
    }
}

/// An app that is installed.
#[component]
fn AppRow(app: App, accounts: usize) -> Element {
    let shared = Shared::use_it();
    let note = match accounts {
        0 => "No accounts".to_owned(),
        1 => "1 account".to_owned(),
        more => format!("{more} accounts"),
    };
    rsx! {
        li { class: "entry app-row",
            span { class: "sign", Picture { icon: picture(app) } }
            button {
                class: "open",
                r#type: "button",
                onclick: move |_| shared.open(app),
                "{app.name()} "
                small { "{note}" }
            }
            Button { label: "Open", about: app.name(), onclick: move |()| shared.open(app) }
        }
    }
}

/// An account, and the way to its page.
#[component]
fn AccountRow(account: AccountInfo, asks: bool) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let apps = names(used_in(&account));
    let sign_in = account.state == State::SignIn;
    let fine = account.state == State::Active && account.waiting_until.is_none();
    rsx! {
        li { class: "entry",
            Mark { letters: shared.letters(&account.id) }
            button {
                class: "open",
                r#type: "button",
                "aria-label": "Manage {account.name}, {account.subtitle()}",
                onclick: move |_| shared.go(Page::Account(id.clone())),
                "{account.name}"
                small { "{account.subtitle()}" }
            }
            span { class: "apps quiet", if apps.is_empty() { "No apps" } else { "{apps}" } }
            span { class: if fine { "state fine" } else { "state" },
                Standing { account: account.clone() }
            }
            if asks {
                span { class: "do",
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
                }
            }
        }
    }
}
