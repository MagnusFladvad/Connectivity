//! Settings, and how much storage each account uses.

use accounts_client::AccountInfo;
use app_ui::parts::{Mark, Progress, Section, TitleBar};
use dioxus::prelude::*;

use super::Shared;
use super::accounts::{about, used};
use super::choosing::ChosenSettings;

#[component]
pub(super) fn SettingsPage() -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    rsx! {
        div {
            TitleBar { title: "Settings" }
            {shared.every_app()}
            ChosenSettings {}
            Section { title: "Storage used",
                ul {
                    for account in accounts {
                        StorageLine { key: "{account.id}", account }
                    }
                }
            }
        }
    }
}

#[component]
fn StorageLine(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let storage = shared.use_loaded(move |drive| {
        let id = id.clone();
        async move { drive.hub.files(&id).await?.storage().await }
    });
    rsx! {
        li { class: "storage",
            Mark { letters: shared.letters(&account.id) }
            span {
                strong { "{account.name}" }
                span { class: "quiet", "{about(&account)}" }
            }
            match &*storage.read() {
                None => rsx! { p { class: "quiet", role: "status", "Loading…" } },
                Some(Err(problem)) => rsx! { p { role: "alert", "{problem}" } },
                Some(Ok(storage)) => rsx! {
                    Progress { label: "Storage of {account.title()}", done: storage.used, all: storage.total }
                    span { class: "quiet", "{used(storage)}" }
                },
            }
        }
    }
}
