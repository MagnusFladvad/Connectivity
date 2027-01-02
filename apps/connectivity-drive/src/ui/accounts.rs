//! The first page: every account, as a folder.

use account_guard::State;
use accounts_client::AccountInfo;
use app_ui::parts::{Mark, Row};
use app_ui::words;
use dioxus::prelude::*;

use super::dialogs::Target;
use super::head::Head;
use super::{Page, Shared, hands};
use crate::{Problem, Storage};

/// What goes under an account's name.
pub(super) fn about(account: &AccountInfo) -> String {
    let about = account.subtitle();
    if account.state == State::Active {
        about
    } else {
        format!("{about}. Stopped")
    }
}

/// How much of an account's storage is used.
pub(super) fn used(storage: &Storage) -> String {
    format!(
        "{} of {}",
        words::size(storage.used),
        words::size(storage.total)
    )
}

#[component]
pub(super) fn AllFiles(accounts: Vec<AccountInfo>) -> Element {
    rsx! {
        section { class: "files", "aria-label": "All files",
            Head { crumbs: vec![("All files".to_owned(), None)] }
            ul {
                for account in accounts {
                    AccountRow { key: "{account.id}", account }
                }
            }
        }
    }
}

#[component]
fn AccountRow(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let storage = shared.use_loaded({
        let id = id.clone();
        move |drive| {
            let id = id.clone();
            async move { drive.hub.files(&id).await?.storage().await }
        }
    });
    let used = match &*storage.read() {
        Some(Ok(storage)) => used(storage),
        Some(Err(Problem::NoDrive)) => "Not set up yet".to_owned(),
        Some(Err(_)) => "Can't be reached".to_owned(),
        None => "…".to_owned(),
    };
    rsx! {
        li {
            "data-into": "{account.id}",
            "data-into-name": "{account.name}",
            ondrop: {
                let to = Target::top(&account);
                move |event| hands::dropped_on(shared, &event, to.clone())
            },
            Row {
                name: account.name.clone(),
                about: about(&account),
                mark: rsx! { Mark { letters: shared.letters(&account.id) } },
                end: rsx! { span { class: "quiet", "{used}" } },
                onclick: move |()| shared.go(Page::Folder(id.clone(), None)),
            }
        }
    }
}
