//! Settings: what is the same for every account and every app (sketch
//! connectivity-6).

use accounts_client::{AccountId, AccountInfo, Accounts};
use app_ui::parts::{Button, Icon, Line, Look, Section, TitleBar};
use dioxus::prelude::*;

use super::{Page, Question, Shared};
use crate::claude::{self, State};

#[component]
pub(super) fn SettingsPage() -> Element {
    let shared = Shared::use_it();
    rsx! {
        TitleBar { title: "Settings" }
        {shared.every_app()}
        Section { title: "Only in this app",
            ClaudeLine {}
            Line { label: "Version", value: env!("CARGO_PKG_VERSION") }
            p { class: "quiet", "Updates come with the updates of your computer." }
        }
        AccountsPart {}
    }
}

#[component]
fn ClaudeLine() -> Element {
    let mut shared = Shared::use_it();
    // The Claude app writes its file too, so it is read whenever this is shown.
    use_hook(|| shared.claude.set(claude::state()));
    let state = (shared.claude)();
    let (can_add, can_remove) = match &state {
        State::Here { added, left } => (!left.is_empty(), !added.is_empty()),
        State::Missing | State::Unreadable(_) => (false, false),
    };
    rsx! {
        div { class: "line",
            div { class: "what",
                span { "Claude app" }
                p { class: "hint",
                    "{state.text().trim_end_matches('.')}. "
                    if can_remove {
                        "Quit the Claude app and open it again to use them."
                    } else {
                        "Lets Claude use your Connectivity apps (MCP)."
                    }
                }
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
    }
}

#[component]
fn AccountsPart() -> Element {
    let shared = Shared::use_it();
    let accounts = (shared.accounts)();
    let several = accounts.len() > 1;
    let add = move |()| shared.go(Page::Add);
    rsx! {
        Section { title: "Accounts",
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
                span { "{account.name}" }
                p { class: "hint", "{account.subtitle()}" }
            }
            if last > 0 {
                div { class: "order",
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
}
