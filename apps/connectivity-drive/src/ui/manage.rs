//! Versions, computers, transfers and settings.

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Card, Dialog, Icon, Line, Look, Picture, Progress, Switch, Weight};
use app_ui::{Platform, use_platform, words};
use dioxus::prelude::*;

use super::dialogs::close;
use super::listing::{Crumbs, Dots};
use super::load::use_loaded;
use super::menu::{self, Subject};
use super::{Here, ManageAccounts, Page, Problems, Shared, explorer, send};
use crate::preview::Preview;
use crate::{Computer, IfTaken, Job, Problem, Status, Transfer, Version};

/// What to show until an answer is there, or when there is none.
pub(super) fn waiting<T>(answer: Option<&Result<T, Problem>>) -> Element {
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

/// The versions of a file, in a dialog.
#[component]
pub fn Versions(here: Here) -> Element {
    let shared = Shared::use_it();
    let read = use_loaded({
        let here = here.clone();
        move |ready| {
            let (account, id) = (here.account.id.clone(), here.item.id.clone());
            async move { ready.hub.files(&account).await?.versions(&id).await }
        }
    });
    rsx! {
        Dialog {
            title: "Version history of {here.item.name}",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Close", onclick: move |()| close(shared) }
            },
            Problems {}
            match &*read.read() {
                Some(Ok(versions)) => rsx! {
                    ul {
                        for version in versions.clone() {
                            li { key: "{version.id}", VersionLine { here: here.clone(), version } }
                        }
                    }
                },
                answer => waiting(answer.as_ref()),
            }
            p { class: "quiet", "How long older versions are kept depends on the account's plan and its settings at the service." }
        }
    }
}

#[component]
fn VersionLine(here: Here, version: Version) -> Element {
    let shared = Shared::use_it();
    let when = words::time(version.uploaded);
    let on_web = use_platform() == Platform::Web;
    let address = |show| send::address(std::slice::from_ref(&here), Some(&version.id), show);
    let can_show = Preview::of(&here.item).is_some();
    let restore = {
        let (here, version) = (here.clone(), version.id.clone());
        move |()| {
            let (here, version) = (here.clone(), version.clone());
            shared.act(
                "Restored. The content it had is kept as a version.",
                async move |ready| {
                    let files = ready.hub.files(&here.account.id).await?;
                    files.restore_version(&here.item.id, &version).await
                },
            );
            // The service may take a few seconds.
            shared.say("Restoring.");
        }
    };
    rsx! {
        Line { label: when.clone(), value: about_version(&version),
            if on_web {
                if can_show {
                    a { class: "button", href: address(true), target: "_blank", rel: "noreferrer noopener", "Open" }
                }
                a { class: "button", href: address(false), download: "", "Download" }
            } else {
                Button {
                    label: "Open",
                    about: "the version of {when}",
                    onclick: {
                        let (here, version) = (here.clone(), version.id.clone());
                        move |()| menu::open(shared, &here, Some(&version))
                    },
                }
            }
            if !version.current {
                Button { label: "Restore", about: "the version of {when}", onclick: restore }
            }
        }
    }
}

/// Whether it is the current one, and its size.
fn about_version(version: &Version) -> String {
    let current = version.current.then(|| "Current".to_owned());
    let size = version.size.map(words::size);
    [current, size]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}

/// The computers in an account, each a folder.
#[component]
pub fn Computers(account: AccountId) -> Element {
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
    let top = Page::Folder(account.id.clone(), None);
    let crumbs = vec![
        ("All files".to_owned(), Some(Page::All)),
        (account.name.clone(), Some(top)),
        ("Computers".to_owned(), None),
    ];
    rsx! {
        section { class: "files", "aria-label": "Computers",
            div { class: "bar", Crumbs { crumbs } }
            if computers.is_empty() {
                p { class: "page quiet", "No computer syncs its folders to this account." }
            }
            ul {
                for computer in computers.clone() {
                    ComputerRow { key: "{computer.id}", account: account.clone(), computer }
                }
            }
        }
    }
}

#[component]
fn ComputerRow(account: AccountInfo, computer: Computer) -> Element {
    let mut shared = Shared::use_it();
    let subject = Subject::Computer(account.clone(), computer.clone());
    let synced = match computer.synced {
        Some(time) => format!("Synced {}", words::time(time)),
        None => "Not known when it synced".to_owned(),
    };
    let page = Page::Folder(account.id.clone(), Some(computer.folder.clone()));
    rsx! {
        li {
            class: "item computer",
            "data-key": "{subject.key()}",
            onclick: move |_| shared.go(page.clone()),
            oncontextmenu: {
                let subject = subject.clone();
                move |event: MouseEvent| {
                    event.prevent_default();
                    let at = event.client_coordinates();
                    shared.menu.set(Some((subject.clone(), Some((at.x, at.y)))));
                }
            },
            span {}
            Picture { icon: Icon::Computer }
            div { class: "name",
                button { r#type: "button", "{computer.name}" }
                span { class: "quiet", "{synced}" }
            }
            Dots { subject: subject.clone(), name: computer.name.clone() }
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
    let mut transfers = shared.transfers.read().clone();
    // Nothing moves any more once a file is open.
    transfers.retain(|transfer| transfer.status != Status::Open);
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
                p { class: "quiet", "Downloads and copies appear here while they run." }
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
        Job::Open { account: from, .. } => {
            format!(
                "Download from {}. It opens when it is ready.",
                account(from)
            )
        }
        Job::Copy { to, .. } => format!("Copy to {}", account(to)),
    };
    let opens = matches!(transfer.job, Job::Open { .. });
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
            div { class: "buttons",
                if !over && opens {
                    Button { label: "Stop", about: "downloading {transfer.name}", onclick: act(crate::Transfers::cancel) }
                } else if !over {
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
                    p { "Signing in and out is done in Connectivity." }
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
            InExplorer { account: account.clone() }
        }
    }
}

/// Whether the account is a folder in the file explorer. That is on the
/// computer Drive runs on, so a browser doesn't offer it.
#[component]
fn InExplorer(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    // What the user just asked for, while it isn't done.
    let mut wanted = use_signal(|| None::<bool>);
    // After every change, also one from a notice.
    use_effect(move || {
        let _ = shared.changes.read();
        wanted.set(None);
    });
    let ready = shared.ready.read().clone();
    let (Some(ready), Platform::Desktop) = (ready, use_platform()) else {
        return rsx! {};
    };
    let on = wanted().unwrap_or_else(|| ready.folders.chosen().contains(&account.id));
    rsx! {
        Switch {
            label: "Show in file explorer",
            hint: "Browse the files online, and paste files to add them. Nothing is saved on this computer. All your programs can read them.",
            on,
            onchange: move |on| {
                if wanted.peek().is_none() {
                    wanted.set(Some(on));
                    explorer::choose(shared, &account, on);
                }
            },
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
