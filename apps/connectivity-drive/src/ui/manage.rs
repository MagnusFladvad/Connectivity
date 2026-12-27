//! Versions, computers, transfers and storage (sketch drive-3).

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Card, Icon, Line, LinkButton, Look, Progress, Switch, Weight};
use app_ui::{Platform, use_platform, words};
use dioxus::prelude::*;

use super::detail::{Download, Inside};
use super::load::use_loaded;
use super::{Here, ManageAccounts, Page, Question, Shared};
use crate::services::website;
use crate::{IfTaken, ItemId, Job, Problem, Status, Transfer};

/// What to show until an answer is there, or when there is none.
fn waiting<T>(answer: Option<&Result<T, Problem>>) -> Element {
    match answer {
        Some(Err(problem)) => rsx! {
            div { class: "page", role: "alert",
                Card { title: "Can't show this", weight: Weight::Danger, p { "{problem}" } }
            }
        },
        _ => rsx! {
            div { class: "page", role: "status", p { "Loading…" } }
        },
    }
}

#[component]
pub fn Versions(account: AccountId, item: ItemId) -> Element {
    let shared = Shared::use_it();
    let mut shown = use_signal(|| None::<String>);
    let read = use_loaded(move |ready| {
        let (account, item) = (account.clone(), item.clone());
        async move {
            let info = ready.hub.find_account(&account.0).await?;
            let files = ready.hub.files(&account).await?;
            let (item, versions) = futures_util::join!(files.item(&item), files.versions(&item));
            Ok::<_, Problem>((
                Here {
                    account: info,
                    item: item?,
                },
                versions?,
            ))
        }
    });
    let answer = read.read();
    let Some(Ok((here, versions))) = &*answer else {
        return waiting(answer.as_ref());
    };
    let (here, versions) = (here.clone(), versions.clone());
    let preview = shown();
    rsx! {
        div { class: "page",
            div { class: "heading",
                h2 { "Version history: {here.item.name}" }
                Button { label: "Go back", onclick: move |()| shared.back() }
            }
            p { class: "quiet", "How long older versions are kept depends on the account's plan and its settings at the service." }
            div { class: "cards",
                Card { title: "Versions",
                    for version in versions {
                        div { key: "{version.id}",
                            Line {
                                label: words::time(version.uploaded),
                                value: about_version(&version),
                            }
                            div { class: "buttons",
                                if !version.current {
                                    Button {
                                        label: "Restore version",
                                        look: Look::Primary,
                                        onclick: {
                                            let (here, version) = (here.clone(), version.id.clone());
                                            move |()| {
                                                let (here, version) = (here.clone(), version.clone());
                                                shared.act("Restored. The content it had is kept as a version.", async move |ready| {
                                                    let files = ready.hub.files(&here.account.id).await?;
                                                    files.restore_version(&here.item.id, &version).await
                                                });
                                                // The service may take a few seconds.
                                                shared.say("Restoring.");
                                            }
                                        },
                                    }
                                }
                                Button {
                                    label: "Preview",
                                    onclick: {
                                        let id = version.id.clone();
                                        move |()| shown.set(Some(id.clone()))
                                    },
                                }
                                Download { items: vec![here.clone()], version: version.id.clone() }
                            }
                        }
                    }
                }
                if let Some(version) = preview {
                    Card { title: "Preview",
                        div { class: "preview", role: "region", "aria-label": "Preview of the version", tabindex: "0",
                            Inside { key: "{version}", here, version }
                        }
                    }
                }
            }
        }
    }
}

/// Whether it is the current one, and its size.
fn about_version(version: &crate::Version) -> String {
    let current = version.current.then(|| "Current".to_owned());
    let size = version.size.map(words::size);
    [current, size]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}

#[component]
pub fn Computers(account: AccountId) -> Element {
    let shared = Shared::use_it();
    let read = use_loaded(move |ready| {
        let account = account.clone();
        async move {
            let info = ready.hub.find_account(&account.0).await?;
            let computers = ready.hub.files(&account).await?.computers().await?;
            Ok::<_, Problem>((info, computers))
        }
    });
    let answer = read.read();
    let Some(Ok((account, computers))) = &*answer else {
        return waiting(answer.as_ref());
    };
    let (account, computers) = (account.clone(), computers.clone());
    rsx! {
        div { class: "page",
            h2 { "{account.title()}: Computers" }
            if computers.is_empty() {
                p { class: "quiet", "No computer syncs its folders to this account." }
            }
            div { class: "cards",
                for computer in computers {
                    Card { key: "{computer.id}", title: computer.name.clone(),
                        Line {
                            label: "Synced",
                            value: computer.synced.map_or_else(|| "Not known".to_owned(), words::time),
                        }
                        div { class: "buttons",
                            Button {
                                label: "Show folders",
                                look: Look::Primary,
                                onclick: {
                                    let page = Page::Folder(account.id.clone(), Some(computer.folder.clone()));
                                    move |()| shared.go(page.clone())
                                },
                            }
                            Button {
                                label: "Rename computer",
                                onclick: {
                                    let (account, computer) = (account.clone(), computer.clone());
                                    move |()| shared.ask(Question::RenameComputer(account.clone(), computer.clone()))
                                },
                            }
                            Button {
                                label: "Remove computer",
                                look: Look::Danger,
                                onclick: {
                                    let (account, computer) = (account.clone(), computer.clone());
                                    move |()| shared.ask(Question::RemoveComputer(account.clone(), computer.clone()))
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

fn state(transfer: &Transfer) -> String {
    match &transfer.status {
        Status::Waiting => "Waiting".to_owned(),
        Status::Running => format!("{} percent", transfer.percent()),
        Status::Paused => format!("Paused at {} percent", transfer.percent()),
        Status::Done => "Done".to_owned(),
        Status::Open => "On this computer".to_owned(),
        Status::Failed(_) => "Failed".to_owned(),
        Status::Cancelled => "Cancelled".to_owned(),
    }
}

#[component]
pub fn TransfersPage() -> Element {
    let shared = Shared::use_it();
    let transfers = shared.transfers.read().clone();
    let is_over = transfers
        .iter()
        .any(|t| matches!(t.status, Status::Done | Status::Cancelled));
    rsx! {
        div { class: "page",
            div { class: "heading",
                h2 { "Transfers" }
                if is_over {
                    Button {
                        label: "Clear finished",
                        onclick: move |()| {
                            if let Some(ready) = shared.ready.peek().as_ref() {
                                ready.transfers.clear();
                            }
                        },
                    }
                }
            }
            if transfers.is_empty() {
                p { class: "quiet", "Uploads, downloads and copies appear here." }
            }
            div { class: "cards",
                for transfer in transfers.into_iter().rev() {
                    OneTransfer { key: "{transfer.id}", id: transfer.id }
                }
            }
        }
    }
}

#[component]
fn OneTransfer(id: u64) -> Element {
    let shared = Shared::use_it();
    let Some(transfer) = shared.transfers.read().iter().find(|t| t.id == id).cloned() else {
        return rsx! {};
    };
    let account = |id: &AccountId| shared.account(id).map_or_else(String::new, |a| a.title());
    let what = match &transfer.job {
        Job::Upload { account: to, .. } => format!("Upload to {}", account(to)),
        Job::Download { account: from, .. } => format!("Download from {}", account(from)),
        Job::Open { account: from, .. } => format!("Open from {}", account(from)),
        Job::Copy { to, .. } => format!("Copy to {}", account(to)),
    };
    let over = transfer.status.is_over();
    let paused = transfer.status == Status::Paused;
    let taken = matches!(transfer.status, Status::Failed(Problem::NameTaken { .. }));
    let again = matches!(transfer.status, Status::Failed(_) | Status::Cancelled);
    let act = move |action: fn(&crate::Transfers, u64)| {
        move |()| {
            if let Some(ready) = shared.ready.peek().as_ref() {
                action(&ready.transfers, id);
            }
        }
    };
    rsx! {
        Card { title: transfer.name.clone(),
            Line { label: what, value: state(&transfer) }
            if !over {
                Progress { label: "Progress of {transfer.name}", done: transfer.done, all: transfer.total }
            }
            if let Status::Failed(problem) = &transfer.status {
                p { role: "alert", "{problem}" }
            }
            if let Some(note) = &transfer.note {
                p { class: "quiet", "{note}" }
            }
            if let Some(path) = &transfer.result {
                p { class: "quiet link", "{path.display()}" }
            }
            div { class: "buttons",
                if !over {
                    Button {
                        label: if paused { "Go on" } else { "Pause" },
                        icon: if paused { Icon::Play } else { Icon::Pause },
                        onclick: act(if paused { |t, id| t.pause(id, false) } else { |t, id| t.pause(id, true) }),
                    }
                    Button { label: "Cancel", look: Look::Danger, onclick: act(crate::Transfers::cancel) }
                }
                if taken {
                    Button { label: "Keep both", onclick: act(|t, id| t.try_again(id, Some(IfTaken::KeepBoth))) }
                    Button { label: "New version", onclick: act(|t, id| t.try_again(id, Some(IfTaken::Replace))) }
                    Button { label: "Skip", onclick: act(|t, id| t.try_again(id, Some(IfTaken::Skip))) }
                } else if again {
                    Button { label: "Try again", icon: Icon::Refresh, onclick: act(|t, id| t.try_again(id, None)) }
                }
            }
        }
    }
}

/// Storage, and what is set at the service.
#[component]
pub fn Overview() -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    rsx! {
        div { class: "page",
            h2 { "Settings" }
            div { class: "cards",
                for account in accounts {
                    AccountCard { key: "{account.id}", account }
                }
                Card { title: "Accounts",
                    p { "Sign in, choose the default account and which accounts appear in views of all accounts." }
                    ManageAccounts {}
                }
            }
        }
    }
}

#[component]
fn AccountCard(account: AccountInfo) -> Element {
    let id = account.id.clone();
    let storage = use_loaded(move |ready| {
        let id = id.clone();
        async move { ready.hub.files(&id).await?.storage().await }
    });
    rsx! {
        Card { title: account.name.clone(),
            p { class: "quiet", "{account.subtitle()}" }
            match &*storage.read() {
                None => rsx! { p { role: "status", "Loading…" } },
                Some(Err(problem)) => rsx! { p { role: "alert", "{problem}" } },
                Some(Ok(storage)) => rsx! {
                    Line {
                        label: "Storage used",
                        value: "{words::size(storage.used)} of {words::size(storage.total)}",
                    }
                    Progress { label: "Storage of {account.title()}", done: storage.used, all: storage.total }
                    Line { label: "By files", value: words::size(storage.files) }
                },
            }
            InFileManager { account: account.clone() }
            p { class: "quiet", "How long versions are kept, emails about shared files and imports from other services are set at the service." }
            div { class: "buttons",
                LinkButton { label: "Open in browser", href: website(account.service) }
            }
        }
    }
}

/// Whether the account is a folder in the file manager. That is on the computer
/// Drive runs on, so a browser doesn't offer it.
#[component]
fn InFileManager(account: AccountInfo) -> Element {
    let mut shared = Shared::use_it();
    // What the user just asked for, while it isn't done.
    let mut wanted = use_signal(|| None::<bool>);
    let ready = shared.ready.read().clone();
    let (Some(ready), Platform::Desktop) = (ready, use_platform()) else {
        return rsx! {};
    };
    let folders = ready.folders;
    let on = wanted().unwrap_or_else(|| folders.chosen().contains(&account.id));
    let choose = move |on: bool| {
        if wanted.peek().is_some() {
            return;
        }
        wanted.set(Some(on));
        shared.problem.set(None);
        let (folders, account) = (folders.clone(), account.clone());
        spawn(async move {
            match folders.choose(&account, on).await {
                Ok(()) if on => shared.say("The folder is in the file manager now."),
                Ok(()) => shared.say("The folder is gone from the file manager."),
                Err(problem) => shared.problem.set(Some(problem.to_string())),
            }
            wanted.set(None);
        });
    };
    rsx! {
        Switch {
            label: "Show in the file manager",
            hint: "Browse the files online, read only. Nothing is saved on this computer. All your programs can read them.",
            on,
            onchange: choose,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_tells_its_size_and_if_it_is_current() {
        let mut version = crate::Version {
            id: "a".to_owned(),
            current: true,
            uploaded: 0,
            size: Some(5),
        };
        assert_eq!(about_version(&version), "Current, 5 bytes");
        version.current = false;
        assert_eq!(about_version(&version), "5 bytes");
        version.size = None;
        assert_eq!(about_version(&version), "");
    }
}
