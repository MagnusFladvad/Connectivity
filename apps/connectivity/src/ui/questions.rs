//! The dialogs.

use accounts_client::{AccountId, AccountInfo, Accounts, App, names};
use app_ui::parts::{Button, Check, Dialog, Look, TextField};
use dioxus::prelude::*;

use super::{Page, Shared};
use crate::{claude, words};

/// What is asked or shown over the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// Sign out of this account?
    SignOut(AccountId),
    /// Sign out of every account?
    SignOutOfAll,
    /// A new name.
    Rename(AccountId),
    /// Use a paused account again?
    Resume(AccountId),
    /// What happened to an account.
    Details(AccountId),
    /// Let the Claude app use the apps?
    Claude,
}

#[component]
pub fn Questions(question: Question) -> Element {
    let mut shared = Shared::use_it();
    let close = move |()| shared.question.set(None);
    let name = |id: &AccountId| shared.account(id).map(|a| a.name).unwrap_or_default();
    match question {
        Question::SignOut(id) => rsx! {
            SignOut {
                name: name(&id),
                accounts: shared.account(&id).into_iter().collect::<Vec<_>>(),
            }
        },
        Question::SignOutOfAll => rsx! {
            SignOut {
                name: "all accounts",
                accounts: shared.accounts.peek().clone(),
            }
        },
        Question::Rename(id) => rsx! {
            Rename { before: name(&id), id }
        },
        Question::Resume(id) => rsx! {
            Resume { name: name(&id), id }
        },
        Question::Claude => rsx! {
            AddToClaude {}
        },
        Question::Details(id) => rsx! {
            Dialog {
                title: "History of {name(&id)}",
                onclose: close,
                actions: rsx! {
                    Button { label: "Close", look: Look::Primary, onclick: close }
                },
                History { id }
            }
        },
    }
}

#[component]
fn SignOut(name: String, accounts: Vec<AccountInfo>) -> Element {
    let mut shared = Shared::use_it();
    let close = move |()| shared.question.set(None);
    let sign_out = move |()| {
        shared.question.set(None);
        shared.go(Page::Home);
        let accounts = accounts.clone();
        shared.act("Signed out.", async move |client: Accounts| {
            for account in accounts {
                if !client.sign_out(&account.id).await? {
                    let left_open = words::session_left_open(account.service);
                    shared.problem.set(Some(left_open));
                }
            }
            Ok(())
        });
    };
    rsx! {
        Dialog {
            title: "Sign out of {name}?",
            onclose: close,
            actions: rsx! {
                Button { label: "Cancel", onclick: close }
                Button { label: "Sign out", look: Look::Danger, onclick: sign_out }
            },
            p { "Every Connectivity app on this computer stops using it. Nothing at the service is deleted, and you stay signed in in your browser." }
        }
    }
}

#[component]
fn AddToClaude() -> Element {
    let mut shared = Shared::use_it();
    let close = move |()| shared.question.set(None);
    let add = move |()| {
        shared.question.set(None);
        let text = "Added to the Claude app. Restart it to use it.";
        shared.done(text, claude::add());
        shared.claude.set(claude::state());
    };
    let content = names(
        App::USERS
            .iter()
            .copied()
            .filter(|app| app.find().is_some()),
    );
    rsx! {
        Dialog {
            title: "Add to the Claude app?",
            onclose: close,
            actions: rsx! {
                Button { label: "Cancel", onclick: close }
                Button { label: "Add", look: Look::Primary, onclick: add }
            },
            if !content.is_empty() {
                p { "Claude can then see and change what is in {content}, for the accounts that are signed in there. What it reads is sent to Anthropic." }
            }
            p { "It can see your accounts, rename them and pause them. It cannot sign in or out, or resume a paused account." }
            p { class: "quiet", "You can remove it here at any time." }
        }
    }
}

#[component]
fn Rename(id: AccountId, before: String) -> Element {
    let mut shared = Shared::use_it();
    let mut name = use_signal(|| before);
    let close = move |()| shared.question.set(None);
    let save = move |()| {
        if name.peek().trim().is_empty() {
            return;
        }
        shared.question.set(None);
        let (id, name) = (id.clone(), name.peek().clone());
        shared.act("The name is changed.", async move |client: Accounts| {
            client.set_name(&id, &name).await
        });
    };
    let empty = name.read().trim().is_empty();
    rsx! {
        Dialog {
            title: "Name in the apps",
            onclose: close,
            actions: rsx! {
                Button { label: "Cancel", onclick: close }
                Button { label: "Save", look: Look::Primary, disabled: empty, onclick: save.clone() }
            },
            p { "A short name, such as Work or Home. It is only used here." }
            TextField {
                label: "Name",
                value: name(),
                focus: true,
                error: empty.then(|| "A name needs at least one character.".to_owned()),
                oninput: move |text| name.set(text),
                onenter: save,
            }
        }
    }
}

#[component]
fn Resume(id: AccountId, name: String) -> Element {
    let mut shared = Shared::use_it();
    let mut checked = use_signal(|| false);
    let close = move |()| shared.question.set(None);
    let resume = move |()| {
        shared.question.set(None);
        let id = id.clone();
        shared.act("The account works again.", async move |client: Accounts| {
            client.resume(&id).await
        });
    };
    rsx! {
        Dialog {
            title: "Resume {name}?",
            onclose: close,
            actions: rsx! {
                Button { label: "Keep paused", onclick: close }
                Button {
                    label: "Resume",
                    look: Look::Primary,
                    disabled: !checked(),
                    hint: if checked() { None } else { Some("First tick that you have checked the account.".to_owned()) },
                    onclick: resume,
                }
            },
            p { "First open the service in your browser and check that the account works and has no warnings." }
            p { "Connectivity then makes one small call. If it is refused, the account stays paused." }
            Check {
                label: "I have checked the account in the browser",
                checked: checked(),
                onchange: move |on| checked.set(on),
            }
        }
    }
}

/// What happened to an account, newest first, as text the user can select.
#[component]
fn History(id: AccountId) -> Element {
    let shared = Shared::use_it();
    let account = shared.account(&id);
    let events = use_resource(move || {
        let id = id.clone();
        async move {
            let client = (shared.client)()?;
            Some(client.history(&id).await)
        }
    });
    let Some(account) = account else {
        return rsx! {
            p { "The account is not in Connectivity any more." }
        };
    };
    match &*events.read() {
        Some(Some(Ok(events))) if events.is_empty() => rsx! {
            p { "Nothing has stopped this account." }
        },
        Some(Some(Ok(events))) => rsx! {
            p { class: "quiet", "There are no addresses or file names in this list, so you can show it to others." }
            ul { class: "events",
                for event in events.iter().rev() {
                    li { "{words::event(account.service, event)}" }
                }
            }
        },
        Some(Some(Err(failure))) => rsx! {
            p { role: "alert", "{failure}" }
        },
        _ => rsx! {
            p { role: "status", "Reading…" }
        },
    }
}
