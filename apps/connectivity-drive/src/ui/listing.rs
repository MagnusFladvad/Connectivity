//! A page with items (docs/sketches, Drive).

use std::time::Duration;

use accounts_client::AccountInfo;
use app_ui::parts::{Button, Icon, Line, LinkButton, Look, Notice, Section};
use app_ui::window::Missing;
use dioxus::prelude::*;

use super::choosing::Strip;
use super::head::Head;
use super::load::load;
use super::rows::{Items, Names};
use super::{Here, Page, Shared, hands};
use crate::{Invitation, SavedLink};

/// How long a page may take before it says what it waits for.
const SLOW: Duration = Duration::from_secs(1);

#[component]
pub(super) fn Listing(page: ReadSignal<Page>) -> Element {
    let mut shared = Shared::use_it();
    let loaded = shared.use_loaded(move |drive| load(drive, page()));
    // What is ticked stays so, as it is now; what is gone isn't.
    use_effect(move || {
        let loaded = loaded.read();
        let Some(Ok(loaded)) = &*loaded else {
            return;
        };
        shared.folder.set(loaded.folder.clone());
        let before = shared.ticked.peek().clone();
        let mut now = before.clone();
        now.retain_mut(|ticked| {
            let found = loaded.items().find(|here| here.key() == ticked.key());
            if let Some(found) = found {
                ticked.clone_from(found);
            }
            found.is_some()
        });
        if now != before {
            shared.ticked.set(now);
        }
    });
    // The newest and the best come first where that is what the page is for.
    let order = hands::order(shared, &page());
    use_effect(move || {
        let order = hands::order(shared, &page());
        if let Some(Ok(loaded)) = &*loaded.read() {
            let mut loaded = loaded.clone();
            if let Some(order) = order {
                loaded.sort(order);
            }
            shared.shown.set(loaded.items().cloned().collect());
        }
    });
    let in_folder = matches!(page(), Page::Folder(..));
    let in_trash = page() == Page::Trash;
    let answer = loaded.read();
    let loaded = match &*answer {
        Some(Ok(loaded)) => {
            let mut loaded = loaded.clone();
            if let Some(order) = order {
                loaded.sort(order);
            }
            loaded
        }
        // The way there stays, so that the user can go on.
        other => {
            return rsx! {
                section { class: "files",
                    Head { crumbs: crumbs(shared, &page()), in_trash, has_looks: true }
                    if let Some(Err(problem)) = other {
                        Notice { title: "Can't show this", danger: true,
                            p { "{problem}" }
                            div { class: "buttons",
                                Button { label: "Try again", icon: Icon::Refresh, onclick: move |()| shared.refresh() }
                                Button { label: "Go back", onclick: move |()| shared.back() }
                            }
                        }
                    } else {
                        Waiting { page: page() }
                    }
                }
            };
        }
    };
    let several_accounts = page().account().is_none();
    let items: Vec<Here> = loaded.items().cloned().collect();
    let name = loaded.crumbs.last().map(|(name, _)| name.clone());
    let is_empty = items.is_empty() && loaded.computers.is_none();
    let tiles = (shared.tiles)();
    rsx! {
        section { class: "files", "aria-label": name,
            Head { crumbs: loaded.crumbs.clone(), in_trash, has_looks: true }
            Missing { failed: loaded.failed.clone(), onretry: move |()| shared.refresh() }
            if in_folder {
                Strip { trail: loaded.trail.clone() }
            }
            for (account , invitation) in loaded.invitations.clone() {
                InvitationNotice { key: "{invitation.id}", account, invitation }
            }
            if is_empty && loaded.links.is_empty() {
                p { class: "page quiet", role: "status",
                    match page() {
                        _ if in_folder => "This folder is empty.",
                        Page::Trash => "The trash is empty.",
                        Page::Search(_) => "Nothing has that name.",
                        _ => "Nothing here.",
                    }
                }
            } else {
                if !tiles && !is_empty {
                    Names { items, several_accounts, order, sortable: page() != Page::Recent, in_trash }
                }
                for (title , items) in loaded.groups.clone() {
                    if let Some(title) = title {
                        Section { title,
                            if items.is_empty() {
                                p { class: "quiet", "Nothing here." }
                            }
                            Items { items, in_trash, several_accounts }
                        }
                    } else {
                        Items { items, in_trash, several_accounts, computers: loaded.computers.clone(), within: loaded.trail.clone() }
                    }
                }
            }
            if !loaded.links.is_empty() {
                Section { title: "Saved links",
                    for (account , link) in loaded.links.clone() {
                        SavedLinkLine { key: "{link.id}", account, link }
                    }
                }
            }
        }
    }
}

/// The way to a page that is not read yet, or can't be.
fn crumbs(shared: Shared, page: &Page) -> Vec<(String, Option<Page>)> {
    let here = |name: &str| (name.to_owned(), None);
    match page {
        Page::Recent => vec![here("Recent")],
        Page::Shared => vec![here("Shared")],
        Page::Trash => vec![here("Trash")],
        Page::Search(text) => vec![here(&format!("Search: {text}"))],
        page => {
            let account = shared.account_here();
            let name = account.as_ref().map_or("…", |account| &*account.name);
            let mut way = vec![("All files".to_owned(), Some(Page::All)), here(name)];
            if let (Page::Folder(id, Some(_)), Some(top)) = (page, way.last_mut()) {
                top.1 = Some(Page::Folder(id.clone(), None));
                way.push(here("…"));
            }
            way
        }
    }
}

/// What the page waits for, if it takes long.
#[component]
fn Waiting(page: Page) -> Element {
    let mut is_slow = use_signal(|| false);
    use_future(move || async move {
        tokio::time::sleep(SLOW).await;
        is_slow.set(true);
    });
    rsx! {
        div { class: "page",
            p { role: "status", "Loading…" }
            match page {
                Page::Recent | Page::Search(_) => rsx! { NamesRead {} },
                Page::Trash if is_slow() => rsx! {
                    p { class: "quiet", "The name of everything in the trash is read first. With hundreds of items, that takes a few seconds." }
                },
                _ => rsx! {},
            }
        }
    }
}

/// How far the first reading of every name is. It takes long in a large drive.
#[component]
fn NamesRead() -> Element {
    let shared = Shared::use_it();
    let mut count = use_signal(|| None::<usize>);
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let drive = shared.hub.peek().clone();
            let now = drive.and_then(|drive| drive.hub.names_read());
            if now != *count.peek() {
                count.set(now);
            }
        }
    });
    rsx! {
        if let Some(count) = count() {
            p { "The first time, every name in your accounts must be read. You can go on with something else meanwhile." }
            p { class: "quiet", "{count} names so far" }
        }
    }
}

#[component]
fn InvitationNotice(account: AccountInfo, invitation: Invitation) -> Element {
    let shared = Shared::use_it();
    let to = account.title();
    let answer = move |accept: bool| {
        let (account, id) = (account.id.clone(), invitation.id.clone());
        let done = if accept { "Accepted." } else { "Declined." };
        shared.act(done, async move |drive| {
            let files = drive.hub.files(&account).await?;
            files.answer_invitation(&id, accept).await
        });
    };
    let decline = answer.clone();
    let what = if invitation.is_folder {
        "folder"
    } else {
        "file"
    };
    rsx! {
        Notice { title: "Invitation: {invitation.name}",
            p { "{invitation.from} shares this {what} with you. You can {crate::described::role(invitation.role)} it. It was sent to {to}." }
            if !invitation.verified {
                p { strong { "Drive could not prove that it is from them." } }
            }
            div { class: "buttons",
                Button { label: "Accept", look: Look::Primary, onclick: move |()| answer(true) }
                Button { label: "Decline", onclick: move |()| decline(false) }
            }
        }
    }
}

#[component]
fn SavedLinkLine(account: AccountInfo, link: SavedLink) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Line {
            label: link.name.clone(),
            hint: link.password.as_ref().map(|password| format!("Password: {password}")),
            div { class: "buttons",
                LinkButton { label: "Open", href: link.url.clone() }
                Button {
                    label: "Forget",
                    hint: "Takes {link.name} off this list. The link still works.",
                    onclick: move |()| {
                        let (account, id) = (account.id.clone(), link.id.clone());
                        shared.act("The link is off the list.", async move |drive| {
                            drive.hub.files(&account).await?.remove_saved_link(&id).await
                        });
                    },
                }
            }
        }
    }
}
