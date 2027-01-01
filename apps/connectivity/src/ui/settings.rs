//! Settings: what is the same for every account and every app (sketch
//! connectivity-6).

use accounts_client::{AccountId, AccountInfo, Accounts, Service};
use app_ui::parts::{Button, Card, Choice, Icon, Line, Look, Switch};
use app_ui::{Platform, look, use_platform};
use dioxus::prelude::*;

use super::{Page, Question, Shared};
use crate::claude::{self, State};

#[component]
pub(super) fn SettingsPage() -> Element {
    let on_the_desktop = use_platform() == Platform::Desktop;
    rsx! {
        div { class: "page",
            h2 { "Settings" }
            p { class: "quiet", "For every Connectivity app on this computer. What belongs to one account is on its own page." }
            div { class: "cards",
                div { class: "stack",
                    LookCard {}
                    NoticesCard {}
                    // In a browser it may be another computer than the user's.
                    if on_the_desktop {
                        AssistantsCard {}
                    }
                    Card { title: "This app",
                        Line { label: "Version", value: env!("CARGO_PKG_VERSION") }
                        p { class: "quiet", "Updates come with the updates of your computer." }
                    }
                }
                div { class: "stack",
                    AccountsCard {}
                }
            }
        }
    }
}

#[component]
fn LookCard() -> Element {
    let shared = Shared::use_it();
    let mut chosen = use_signal(look::Look::read);
    let options = look::Look::ALL.map(|look| (look.word().to_owned(), look.name().to_owned()));
    rsx! {
        Card { title: "Look",
            Choice {
                label: "Light or dark",
                options: options.to_vec(),
                chosen: chosen().word(),
                onchange: move |word: String| {
                    let Some(look) = look::Look::of(&word) else {
                        return;
                    };
                    chosen.set(look);
                    look.show();
                    shared.done("Saved.", look.keep());
                },
            }
        }
    }
}

/// One switch for every account.
#[component]
fn NoticesCard() -> Element {
    let shared = Shared::use_it();
    let accounts = (shared.accounts)();
    if accounts.is_empty() {
        return rsx! {};
    }
    let on = accounts.iter().all(|account| account.notify);
    rsx! {
        Card { title: "Notices",
            Switch {
                label: "Tell me when an account is paused",
                hint: "Also when a service has signed you out",
                on,
                onchange: move |on| {
                    let ids: Vec<AccountId> = accounts.iter().map(|account| account.id.clone()).collect();
                    shared.act("Saved.", async move |client: Accounts| {
                        for id in ids {
                            client.set_notify(&id, on).await?;
                        }
                        Ok(())
                    });
                },
            }
        }
    }
}

#[component]
fn AssistantsCard() -> Element {
    let mut shared = Shared::use_it();
    // The Claude app writes its file too, so it is read whenever this is shown.
    use_hook(|| shared.claude.set(claude::state()));
    let state = (shared.claude)();
    let (can_add, can_remove) = match &state {
        State::Here { added, left } => (!left.is_empty(), !added.is_empty()),
        State::Missing | State::Unreadable(_) => (false, false),
    };
    rsx! {
        Card { title: "Assistants",
            div { class: "line",
                div { class: "what",
                    "Claude app"
                    p { class: "quiet", "{state.text()}" }
                }
                if can_add {
                    Button {
                        label: "Add",
                        about: "to the Claude app",
                        look: Look::Primary,
                        onclick: move |()| shared.ask(Question::Claude),
                    }
                }
                if can_remove {
                    Button {
                        label: "Remove",
                        about: "from the Claude app",
                        onclick: move |()| {
                            shared.done("Removed from the Claude app.", claude::remove());
                            shared.claude.set(claude::state());
                        },
                    }
                }
            }
            p { class: "quiet",
                if can_remove {
                    "Quit the Claude app and open it again to use them."
                } else {
                    "Lets Claude use your Connectivity apps (MCP)."
                }
            }
        }
    }
}

#[component]
fn AccountsCard() -> Element {
    let shared = Shared::use_it();
    let accounts = (shared.accounts)();
    let several = accounts.len() > 1;
    let add = move |()| shared.go(Page::add(Service::ALL[0]));
    rsx! {
        Card { title: "Accounts",
            if accounts.is_empty() {
                p { "No accounts yet" }
            } else if several {
                p { class: "quiet", "The apps list them in this order." }
            }
            for account in accounts {
                InOrder { key: "{account.id}", account }
            }
            div { class: "buttons",
                Button { label: "Add an account", icon: Icon::Add, onclick: add }
                if several {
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

/// An account, with buttons to move it.
#[component]
fn InOrder(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let order: Vec<AccountId> = shared
        .accounts
        .read()
        .iter()
        .map(|account| account.id.clone())
        .collect();
    let Some(at) = order.iter().position(|id| id == &account.id) else {
        return rsx! {};
    };
    let last = order.len().saturating_sub(1);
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
    rsx! {
        div { class: "line",
            div { class: "what",
                "{account.name}"
                p { class: "quiet", "{account.subtitle()}" }
            }
            if last > 0 {
                Button {
                    label: "Move up",
                    about: account.name.clone(),
                    icon: Icon::Up,
                    icon_only: true,
                    look: Look::Bare,
                    disabled: at == 0,
                    onclick: swap(at.saturating_sub(1)),
                }
                Button {
                    label: "Move down",
                    about: account.name.clone(),
                    icon: Icon::Down,
                    icon_only: true,
                    look: Look::Bare,
                    disabled: at == last,
                    onclick: swap((at + 1).min(last)),
                }
            }
        }
    }
}
