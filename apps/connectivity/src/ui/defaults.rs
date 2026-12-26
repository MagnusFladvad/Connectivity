//! Default accounts and their order (sketch connectivity-6).

use accounts_client::{AccountId, AccountInfo, Accounts, App};
use app_ui::parts::{Button, Card, Choice, Icon, Look};
use dioxus::prelude::*;

use super::Shared;

/// The line for an app's default account.
fn new_things(app: App) -> &'static str {
    match app {
        App::Drive => "Drive: uploads",
        App::Mail => "Mail: new mails",
        App::Calendar => "Calendar: new events",
        App::Accounts => "Accounts",
    }
}

#[component]
pub fn Defaults() -> Element {
    let shared = Shared::use_it();
    let accounts = (shared.accounts)();
    if accounts.is_empty() {
        return rsx! {
            div { class: "page",
                h2 { "Default accounts" }
                p { "Add an account first." }
            }
        };
    }
    rsx! {
        div { class: "page",
            h2 { "Default accounts" }
            div { class: "cards",
                Card { title: "New items are saved in",
                    for &app in App::USERS {
                        DefaultFor { key: "{app:?}", app }
                    }
                    p { class: "quiet", "You can change the account each time you create something." }
                }
                Card { title: "Order of accounts",
                    ol {
                        for (at , account) in accounts.iter().cloned().enumerate() {
                            Place { key: "{account.id}", at, last: at + 1 == accounts.len(), account }
                        }
                    }
                    p { class: "quiet", "Every app lists the accounts in this order." }
                }
            }
        }
    }
}

#[component]
fn DefaultFor(app: App) -> Element {
    let shared = Shared::use_it();
    let accounts = (shared.accounts)();
    let usable: Vec<&AccountInfo> = accounts.iter().filter(|a| a.apps.contains(&app)).collect();
    if usable.is_empty() {
        return rsx! {
            p { "{app.name()} may not use any account." }
        };
    }
    let options = usable
        .iter()
        .map(|a| (a.id.0.clone(), a.name.clone()))
        .collect::<Vec<_>>();
    let chosen = usable
        .iter()
        .find(|a| a.is_default(app))
        .map(|a| a.id.0.clone())
        .unwrap_or_default();
    rsx! {
        Choice {
            label: new_things(app),
            options,
            chosen,
            onchange: move |id| {
                shared.act("Saved.", async move |client: Accounts| client.set_default(app, &AccountId(id)).await);
            },
        }
    }
}

/// One account in the order, with buttons to move it.
#[component]
fn Place(at: usize, last: bool, account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let swap = move |with: usize| {
        let mut order: Vec<AccountId> = shared
            .accounts
            .peek()
            .iter()
            .map(|a| a.id.clone())
            .collect();
        if with < order.len() && at < order.len() {
            order.swap(at, with);
            shared.act("The order is changed.", async move |client: Accounts| {
                client.set_order(&order).await
            });
        }
    };
    rsx! {
        li { class: "line",
            div { class: "what", "{at + 1}. {account.name}" }
            Button {
                label: "Move {account.name} up",
                icon: Icon::Up,
                icon_only: true,
                look: Look::Bare,
                disabled: at == 0,
                onclick: move |()| swap(at.wrapping_sub(1)),
            }
            Button {
                label: "Move {account.name} down",
                icon: Icon::Down,
                icon_only: true,
                look: Look::Bare,
                disabled: last,
                onclick: move |()| swap(at + 1),
            }
        }
    }
}
