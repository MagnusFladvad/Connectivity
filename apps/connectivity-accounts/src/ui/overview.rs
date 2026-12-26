//! The list of accounts, and one account (sketches accounts-1 and -8).

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Accounts, App, Way};
use app_ui::parts::{Button, Card, Icon, Line, LinkButton, Look, Progress, Switch, Weight};
use dioxus::prelude::*;

use super::{Page, Question, Shared};
use crate::words;

/// An account's state, short enough for the list.
fn short_state(state: State) -> &'static str {
    match state {
        State::Active => "Signed in",
        State::SignIn => "Sign in again",
        State::Paused { .. } => "Paused",
    }
}

fn storage(account: &AccountInfo) -> String {
    format!(
        "{} of {} used",
        words::size(account.profile.used_space),
        words::size(account.profile.max_space)
    )
}

#[component]
pub fn Overview(chosen: Option<AccountId>, wanted: String) -> Element {
    let shared = Shared::use_it();
    let accounts = (shared.accounts)();
    if (shared.client)().is_none() {
        return rsx! {
            div { class: "page", role: "status", p { "Starting…" } }
        };
    }
    if accounts.is_empty() {
        return rsx! {
            div { class: "page",
                h2 { "Sign in once, for every app" }
                Card { title: "No accounts yet", weight: Weight::Strong,
                    p { "Add an account here, and the Connectivity apps on this computer can use it." }
                    div { class: "buttons",
                        Button {
                            label: "Add a Proton account",
                            look: Look::Primary,
                            icon: Icon::Add,
                            onclick: move |()| shared.go(Page::SignIn(None, Way::ProtonPage)),
                        }
                    }
                }
            }
        };
    }
    let wanted = wanted.to_lowercase();
    let found: Vec<AccountInfo> = accounts
        .iter()
        .filter(|a| {
            a.name.to_lowercase().contains(&wanted) || a.email.to_lowercase().contains(&wanted)
        })
        .cloned()
        .collect();
    let shown = chosen
        .and_then(|id| shared.account(&id))
        .or_else(|| found.first().cloned());
    let shown_id = shown.as_ref().map(|account| account.id.clone());
    rsx! {
        div { class: "split",
            section { class: "list", "aria-label": "All accounts",
                div { class: "bar",
                    h2 { "All accounts" }
                    if accounts.len() > 1 {
                        Button { label: "Change order", onclick: move |()| shared.go(Page::Defaults) }
                    }
                }
                if found.is_empty() {
                    p { class: "page quiet", role: "status", "No account has that in its name or address." }
                }
                ul {
                    for account in found {
                        li { key: "{account.id}",
                            button {
                                class: "row",
                                r#type: "button",
                                "aria-current": if Some(&account.id) == shown_id.as_ref() { "true" },
                                onclick: {
                                    let id = account.id.clone();
                                    move |_| shared.go(Page::All(Some(id.clone())))
                                },
                                strong { "{account.name}" }
                                span { class: "quiet", "{short_state(account.state)}" }
                                if account.name != account.email {
                                    span { class: "quiet", "{account.email}" }
                                    span {}
                                }
                                span { class: "quiet", "{storage(&account)}" }
                            }
                        }
                    }
                }
            }
            if let Some(account) = shown {
                Account { key: "{account.id}", account }
            }
        }
    }
}

/// Everything about one account.
#[component]
fn Account(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let several = shared.accounts.read().len() > 1;
    let ask = {
        let id = id.clone();
        move |question: fn(AccountId) -> Question| {
            let id = id.clone();
            move |()| shared.ask(question(id.clone()))
        }
    };
    rsx! {
        section { class: "detail page", "aria-label": "{account.name}",
            div { class: "heading",
                h2 { "{account.name}" }
                Button { label: "Sign out", look: Look::Danger, onclick: ask(Question::SignOut) }
                if several {
                    Button {
                        label: "Sign out of all accounts",
                        look: Look::Danger,
                        onclick: move |()| shared.ask(Question::SignOutOfAll),
                    }
                }
            }
            p { class: "quiet", "{account.email}. {words::state(account.service, account.state)}" }
            Standing { account: account.clone() }
            div { class: "cards",
                div { class: "stack",
                    AppsCard { account: account.clone() }
                    ProtectionCard { account: account.clone() }
                }
                div { class: "stack",
                    Card { title: "In the apps",
                        Line { label: "Name in the apps", value: account.name.clone(),
                            Button { label: "Change name", icon: Icon::Edit, icon_only: true, look: Look::Bare, onclick: ask(Question::Rename) }
                        }
                        Switch {
                            label: "Show in combined views",
                            hint: "Views that show several accounts together",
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
                    Card { title: "Sign-ins",
                        for &way in Way::ALL {
                            SignInLine { key: "{way:?}", account: account.clone(), way }
                        }
                        Line { label: "Last signed in", value: words::time(account.signed_in_at) }
                        p { class: "quiet", "Only Connectivity uses these sessions." }
                    }
                    Card { title: "On the Proton page",
                        p { "Password, two-factor authentication, sessions, recovery, plan, preferences and import are changed at Proton." }
                        p { class: "quiet", "Check on that page that it shows this account." }
                        div { class: "buttons",
                            LinkButton { label: "Open Proton in browser", href: account.service.website() }
                        }
                    }
                }
            }
        }
    }
}

/// Whether the account is signed in one way, and the button to do it.
#[component]
fn SignInLine(account: AccountInfo, way: Way) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let done = account.ways.contains(&way);
    let label = if done {
        format!("Sign in again for {}", way.app_names())
    } else {
        format!("Sign in for {}", way.app_names())
    };
    rsx! {
        Line { label: way.app_names(), value: if done { way.text() } else { "Not signed in" } }
        div { class: "buttons",
            Button { label, onclick: move |()| shared.go(Page::SignIn(Some(id.clone()), way)) }
        }
    }
}

/// What to do when the account can't be used now.
#[component]
fn Standing(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let service = account.service.name();
    let way = account.ways.first().copied().unwrap_or(Way::ProtonPage);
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
                        onclick: move |()| shared.go(Page::SignIn(Some(id.clone()), way)),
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
        format!("{}. Needs a sign-in, see Sign-ins", app.purpose())
    }
}

#[component]
fn AppsCard(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Card { title: "Apps that can use this account",
            for &app in App::USERS {
                Switch {
                    key: "{app:?}",
                    label: app.name(),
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
            p { class: "quiet", "More apps appear here as they are made." }
        }
    }
}

#[component]
fn ProtectionCard(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let paused = matches!(account.state, State::Paused { .. });
    let pause = id.clone();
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
                if !paused {
                    Button {
                        label: "Pause now",
                        icon: Icon::Pause,
                        onclick: move |()| {
                            let id = pause.clone();
                            shared.act("The account is paused.", async move |client: Accounts| client.pause(&id).await);
                        },
                    }
                }
                Button { label: "Show history", icon: Icon::Clock, onclick: move |()| shared.ask(Question::Details(details.clone())) }
            }
        }
    }
}
