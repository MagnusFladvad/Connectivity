//! The first page: every account, as a folder.

use account_guard::State;
use accounts_client::AccountInfo;
use app_ui::parts::{Mark, Row};
use app_ui::words;
use dioxus::prelude::*;

use super::choosing::{RuleButton, Strip, mounted};
use super::dialogs::Target;
use super::head::Head;
use super::menu::Subject;
use super::rows::Dots;
use super::{Page, Shared, hands};
use crate::{Column, Problem, Spot, Storage};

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
            Strip { trail: vec![(Spot::Everything, "/".to_owned())] }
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
    let spot = Spot::Account(account.id.clone());
    let way = vec![
        (spot.clone(), account.name.clone()),
        (Spot::Everything, "/".to_owned()),
    ];
    let mounted = mounted(shared, &spot);
    let shows_rule = shared.choices.read().columns.shows(Column::Rule);
    let subject = Subject::Account(account.clone());
    rsx! {
        li {
            "data-key": "{subject.key()}",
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
                end: rsx! {
                    span { class: "account-end",
                        if let Some(mounted) = mounted {
                            span { class: "mounted", "{mounted}" }
                        }
                        if shows_rule {
                            RuleButton { trail: way }
                        }
                        span { class: "quiet", "{used}" }
                        Dots { subject: subject.clone(), name: account.title() }
                    }
                },
                onclick: move |()| shared.go(Page::Folder(id.clone(), None)),
            }
        }
    }
}
