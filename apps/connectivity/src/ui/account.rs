//! One account (sketches connectivity-3 and -7).

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Accounts, App, Way};
use app_ui::parts::{Button, Card, Icon, Line, LinkButton, Look, Progress, Switch, Weight};
use app_ui::{Platform, use_platform};
use dioxus::prelude::*;

use super::home::{at, picture};
use super::{Page, Question, Shared};
use crate::{services, words};

fn storage(account: &AccountInfo) -> String {
    format!(
        "{} of {} used",
        words::size(account.profile.used_space),
        words::size(account.profile.max_space)
    )
}

/// Everything about one account.
#[component]
pub fn AccountPage(id: AccountId) -> Element {
    let shared = Shared::use_it();
    let Some(account) = shared.account(&id) else {
        return rsx! {
            div { class: "page",
                h2 { "This account is not here any more" }
                div { class: "buttons",
                    Button { label: "Home", onclick: move |()| shared.go(Page::Home) }
                }
            }
        };
    };
    let ask = {
        let id = id.clone();
        move |question: fn(AccountId) -> Question| {
            let id = id.clone();
            move |()| shared.ask(question(id.clone()))
        }
    };
    rsx! {
        div { class: "page",
            div { class: "heading",
                h2 { "{account.name}" }
                if !matches!(account.state, State::Paused { .. }) {
                    Button {
                        label: "Pause",
                        icon: Icon::Pause,
                        onclick: {
                            let id = id.clone();
                            move |()| {
                                let id = id.clone();
                                shared.act("The account is paused.", async move |client: Accounts| client.pause(&id).await);
                            }
                        },
                    }
                }
                Button { label: "Sign out", look: Look::Danger, onclick: ask(Question::SignOut) }
            }
            p { class: "quiet", "{at(&account)}. {words::state(account.service, account.state)}" }
            Standing { account: account.clone() }
            div { class: "cards",
                div { class: "stack",
                    AppsCard { account: account.clone() }
                    ProtectionCard { account: account.clone() }
                }
                div { class: "stack",
                    Card { title: "In the apps",
                        Line { label: "Name", value: account.name.clone(),
                            Button { label: "Change name", icon: Icon::Edit, icon_only: true, look: Look::Bare, onclick: ask(Question::Rename) }
                        }
                        Place { id: id.clone() }
                        Switch {
                            label: "Show together with other accounts",
                            on: account.in_combined,
                            onchange: {
                                let id = id.clone();
                                move |on| {
                                    let id = id.clone();
                                    shared.act("Saved.", async move |client: Accounts| client.set_combined(&id, on).await);
                                }
                            },
                        }
                    }
                    ThisSignIn { account: account.clone() }
                    Card { title: "Profile",
                        Line { label: "Address", value: account.email.clone() }
                        if !account.profile.display_name.is_empty() {
                            Line { label: "Display name", value: account.profile.display_name.clone() }
                        }
                        Line { label: "Storage", value: storage(&account) }
                        Progress {
                            label: "Storage used",
                            done: account.profile.used_space,
                            all: account.profile.max_space,
                        }
                    }
                    Card { title: "Changed at {account.service.name()}",
                        p { "{services::settings_there(account.service)}" }
                        p { class: "quiet", "Check on that page that it shows this account." }
                        div { class: "buttons",
                            LinkButton { label: "Open {account.service.name()} in browser", href: account.service.website() }
                        }
                    }
                }
            }
        }
    }
}

/// The account's place in the order of accounts, with buttons to move it.
#[component]
fn Place(id: AccountId) -> Element {
    let shared = Shared::use_it();
    let order: Vec<AccountId> = shared
        .accounts
        .read()
        .iter()
        .map(|account| account.id.clone())
        .collect();
    let all = order.len();
    let Some(at) = order.iter().position(|other| other == &id) else {
        return rsx! {};
    };
    if all < 2 {
        return rsx! {};
    }
    let swap = move |with: usize| {
        let mut order = order.clone();
        order.swap(at, with);
        move |()| {
            let order = order.clone();
            shared.act("The order is changed.", async move |client: Accounts| {
                client.set_order(&order).await
            });
        }
    };
    let (up, down) = (at.saturating_sub(1), (at + 1).min(all - 1));
    rsx! {
        Line { label: "Place in the list of accounts", value: "{at + 1} of {all}",
            Button {
                label: "Move up",
                icon: Icon::Up,
                icon_only: true,
                look: Look::Bare,
                disabled: at == 0,
                onclick: swap(up),
            }
            Button {
                label: "Move down",
                icon: Icon::Down,
                icon_only: true,
                look: Look::Bare,
                disabled: at + 1 == all,
                onclick: swap(down),
            }
        }
    }
}

/// How the account is signed in, and doing it again.
#[component]
fn ThisSignIn(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let missing = words::not_signed_in_for(&account);
    let label = if missing.is_empty() {
        "Sign in again".to_owned()
    } else {
        format!("Sign in for {missing}")
    };
    let page = Page::again(&account);
    rsx! {
        Card { title: "This sign-in",
            Line { label: "Signed in", value: words::time(account.signed_in_at) }
            Line { label: "Password", value: "Not saved" }
            if !missing.is_empty() {
                p { "This sign-in does not cover {missing}. Sign in with your password to use them." }
            }
            div { class: "buttons",
                Button { label, onclick: move |()| shared.go(page.clone()) }
            }
        }
    }
}

/// What to do when the account can't be used now.
#[component]
fn Standing(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let service = account.service.name();
    let page = Page::again(&account);
    match account.state {
        State::Active => {
            let Some(until) = account.waiting_until else {
                return rsx! {};
            };
            rsx! {
                Card { title: "Calls wait until {words::time(until)}", weight: Weight::Strong,
                    p { "{service} asked for fewer calls. The apps go on by themselves." }
                }
            }
        }
        State::SignIn => rsx! {
            Card { title: "Sign in again", weight: Weight::Danger,
                p { "{service} ended the session. The apps can't use this account until you sign in." }
                div { class: "buttons",
                    Button {
                        label: "Sign in",
                        look: Look::Primary,
                        onclick: move |()| shared.go(page.clone()),
                    }
                }
            }
        },
        State::Paused { reason, since } => {
            let details = id.clone();
            rsx! {
                Card { title: "This account is paused", weight: Weight::Danger,
                    p {
                        "{reason.text(service)} Connectivity has made no calls for this account since "
                        "{words::time(since)}, in any app, to protect it. It never resumes by itself."
                    }
                    div { class: "buttons",
                        LinkButton {
                            label: "Open {service} in browser",
                            look: Look::Primary,
                            href: account.service.website(),
                        }
                        Button { label: "Resume", onclick: move |()| shared.ask(Question::Resume(id.clone())) }
                        Button { label: "Show details", onclick: move |()| shared.ask(Question::Details(details.clone())) }
                    }
                }
            }
        }
    }
}

/// What an app does with the account, or what it still needs.
fn hint(account: &AccountInfo, app: App) -> String {
    if account.is_signed_in_for(app) {
        app.purpose().to_owned()
    } else {
        "Needs a sign-in with your password".to_owned()
    }
}

#[component]
fn AppsCard(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let on_the_desktop = use_platform() == Platform::Desktop;
    rsx! {
        Card { title: "Apps that may use this account",
            for app in account.service.apps(Way::Password) {
                Switch {
                    key: "{app:?}",
                    label: app.name(),
                    icon: picture(app),
                    hint: hint(&account, app),
                    on: account.apps.contains(&app),
                    onchange: {
                        let id = account.id.clone();
                        move |on| {
                            let id = id.clone();
                            shared.act("Saved.", async move |client: Accounts| client.set_access(&id, app, on).await);
                        }
                    },
                    if on_the_desktop && app.find().is_some() {
                        Button { label: "Open", about: app.name(), onclick: move |()| shared.open(app) }
                    }
                }
            }
            p { class: "quiet", "Turning an app off does not sign you out." }
        }
    }
}

#[component]
fn ProtectionCard(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let details = id.clone();
    rsx! {
        Card { title: "Protection against blocks",
            p { "These pause the account in every app:" }
            ul {
                for reason in words::WHAT_PAUSES {
                    li { class: "line", key: "{reason}", "{reason}" }
                }
            }
            Switch {
                label: "Tell me when it is paused",
                on: account.notify,
                onchange: move |on| {
                    let id = id.clone();
                    shared.act("Saved.", async move |client: Accounts| client.set_notify(&id, on).await);
                },
            }
            div { class: "buttons",
                Button { label: "Show history", icon: Icon::Clock, onclick: move |()| shared.ask(Question::Details(details.clone())) }
            }
        }
    }
}
