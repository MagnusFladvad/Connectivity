//! The versions of a file, and the computers of an account.

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Dialog, Icon, Line, Notice, Picture};
use app_ui::window::WentWrong;
use app_ui::words;
use dioxus::prelude::*;

use super::dialogs::close;
use super::head::Head;
use super::menu::{self, Subject};
use super::rows::Dots;
use super::{Here, Page, Shared};
use crate::{Computer, Problem, Version, described};

/// What to show until an answer is there, or when there is none.
pub(super) fn waiting<T>(answer: Option<&Result<T, Problem>>) -> Element {
    match answer {
        Some(Err(problem)) => rsx! {
            Notice { title: "Can't show this", danger: true, p { "{problem}" } }
        },
        _ => rsx! {
            p { class: "page", role: "status", "Loading…" }
        },
    }
}

/// The versions of a file, in a dialog.
#[component]
pub(super) fn Versions(here: Here) -> Element {
    let shared = Shared::use_it();
    let read = shared.use_loaded({
        let here = here.clone();
        move |drive| {
            let (account, id) = (here.account.id.clone(), here.item.id.clone());
            async move { drive.hub.files(&account).await?.versions(&id).await }
        }
    });
    rsx! {
        Dialog {
            title: "Version history of {here.item.name}",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Close", onclick: move |()| close(shared) }
            },
            WentWrong { problem: shared.problem }
            match &*read.read() {
                Some(Ok(versions)) => rsx! {
                    ul {
                        for (version , when) in versions.iter().cloned().zip(described::version_times(versions)) {
                            li { key: "{version.id}", VersionLine { here: here.clone(), version, when } }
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
fn VersionLine(here: Here, version: Version, when: String) -> Element {
    let shared = Shared::use_it();
    let restore = {
        let (here, version) = (here.clone(), version.id.clone());
        move |()| {
            let (here, version) = (here.clone(), version.clone());
            shared.act(
                "Restored. The content it had is kept as a version.",
                async move |drive| {
                    let files = drive.hub.files(&here.account.id).await?;
                    files.restore_version(&here.item.id, &version).await
                },
            );
            // The service may take a few seconds.
            shared.say("Restoring.");
        }
    };
    rsx! {
        Line { label: when.clone(), hint: about_version(&version),
            div { class: "buttons",
                Button {
                    label: "Open",
                    about: "the version of {when}",
                    onclick: {
                        let (here, version) = (here.clone(), version.id.clone());
                        move |()| menu::open(shared, &here, Some(&version))
                    },
                }
                if !version.current {
                    Button { label: "Restore", about: "the version of {when}", onclick: restore }
                }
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
pub(super) fn Computers(account: AccountId) -> Element {
    let shared = Shared::use_it();
    let read = shared.use_loaded(move |drive| {
        let account = account.clone();
        async move {
            let info = drive.hub.find_account(&account.0).await?;
            let computers = drive.hub.files(&account).await?.computers().await?;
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
            Head { crumbs }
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
            class: "file",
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
            span { class: "tickless" }
            Picture { icon: Icon::Computer }
            div { class: "name",
                button { r#type: "button", "{computer.name}" }
                div { class: "sub", "{synced}" }
            }
            Dots { subject: subject.clone(), name: computer.name.clone() }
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
