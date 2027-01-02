//! One account (sketches connectivity-3 and -7).

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Accounts, App, Way};
use app_ui::parts::{
    Button, Icon, Line, LinkButton, Look, Mark, Notice, Progress, Section, Switch, TitleBar,
};
use dioxus::prelude::*;

use super::home::picture;
use super::{Page, Question, Shared, Standing};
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
            TitleBar { title: "This account is not here any more" }
            div { class: "text",
                Button { label: "Home", onclick: move |()| shared.go(Page::Home) }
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
    let service = account.service.name();
    rsx! {
        // Not a `TitleBar`: it has the account's letter and state too.
        div { class: "title",
            Mark { letters: shared.letters(&id) }
            div { class: "who",
                h2 { "{account.name}" }
                div { class: "sub quiet",
                    "{account.subtitle()}"
                    Standing { account: account.clone(), whole: true }
                }
            }
            if !matches!(account.state, State::Paused { .. }) {
                Button {
                    label: "Pause",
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
        WhatToDo { account: account.clone() }
        AppsPart { account: account.clone() }
        Section { title: "In the apps",
            Line { label: "Name", value: account.name.clone(),
                Button { label: "Change name", icon: Icon::Edit, icon_only: true, look: Look::Bare, onclick: ask(Question::Rename) }
            }
            Switch {
                label: "Show together",
                hint: "With your other accounts, in views of all accounts",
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
        Section { title: "Protection against blocks",
            div { class: "text",
                p { "These pause the account in every app:" }
                ul { class: "points",
                    for reason in words::WHAT_PAUSES {
                        li { key: "{reason}", "{reason}" }
                    }
                }
                Button { label: "Show history", onclick: ask(Question::Details) }
            }
        }
        Section { title: "Profile",
            if !account.email.is_empty() {
                Line { label: "Address", value: account.email.clone() }
            }
            if !account.profile.display_name.is_empty() {
                Line { label: "Display name", value: account.profile.display_name.clone() }
            }
            if account.profile.max_space > 0 {
                Line { label: "Storage",
                    div { class: "storage",
                    "{storage(&account)}"
                    Progress {
                        label: "Storage used",
                        done: account.profile.used_space,
                        all: account.profile.max_space,
                    }
                }
            }
            }
        }
        Section { title: "Changed at {service}",
            div { class: "text",
                p { "{services::settings_there(account.service)}" }
                p { class: "quiet", "Check on that page that it shows this account." }
                LinkButton { label: "Open {service} in browser", href: account.service.website() }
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
    let (what, how) = if account.ways.contains(&Way::Browser) {
        ("Way", "Imported from your browser".to_owned())
    } else if account.ways.contains(&Way::Password) {
        ("Password", "Not saved".to_owned())
    } else {
        ("Way", format!("On the {} page", account.service.name()))
    };
    rsx! {
        Section { title: "This sign-in",
            Line { label: "Signed in", value: words::time(account.signed_in_at) }
            Line { label: what, value: how }
            div { class: "text",
                if !missing.is_empty() {
                    p { "This sign-in does not cover {missing}. Sign in with your password to use them." }
                }
                Button { label, onclick: move |()| shared.go(page.clone()) }
            }
        }
    }
}

/// What to do when the account can't be used now.
#[component]
fn WhatToDo(account: AccountInfo) -> Element {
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
                Notice { title: "Calls wait until {words::time(until)}",
                    p { "{service} asked for fewer calls. The apps go on by themselves." }
                }
            }
        }
        State::SignIn => rsx! {
            Notice { title: "Sign in again", danger: true,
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
                Notice { title: "This account is paused", danger: true,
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
fn AppsPart(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Section { title: "Apps that may use this account",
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
                }
            }
            if account.service.apps(Way::Password).next().is_none() {
                p { class: "quiet", "No app can use {account.service.name()} yet." }
            } else {
                p { class: "quiet", "Turning an app off does not sign you out." }
            }
        }
    }
}
