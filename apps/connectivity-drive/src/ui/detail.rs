//! What is picked: one item with its preview, or several (sketch drive-1).

use app_ui::parts::{Button, Icon, LinkButton, Look, Menu, MenuEntry, Picture};
use app_ui::{Platform, use_platform, words};
use base64::Engine;
use dioxus::prelude::*;

use super::listing::{Thumbnail, about, icon};
use super::load::{by_account, settle, use_loaded, web_page};
use super::{Here, Page, Question, Shared, send};
use crate::preview::Preview;
use crate::services::{Feature, has};
use crate::{IfTaken, Job, Kind, Problem, Ready};

/// The most of a text that is shown.
const MOST_TEXT: u64 = 200_000;
/// The largest picture that is shown whole in a window.
const MOST_PICTURE: u64 = 30_000_000;

pub(super) fn trash(shared: Shared, items: &[Here]) {
    let groups = by_account(items);
    shared.act(
        "In the trash. You can put it back from there.",
        async move |ready| {
            for (account, ids) in groups {
                settle(ready.hub.files(&account.id).await?.trash(&ids).await?)?;
            }
            Ok(())
        },
    );
}

fn restore(shared: Shared, items: &[Here]) {
    let groups = by_account(items);
    shared.act("It is back where it was.", async move |ready| {
        for (account, ids) in groups {
            settle(ready.hub.files(&account.id).await?.restore(&ids).await?)?;
        }
        Ok(())
    });
}

/// Copies the public link if there is one, else goes to where one is made.
fn copy_link(shared: Shared, here: &Here) {
    let (account, id) = (here.account.id.clone(), here.item.id.clone());
    let Some(ready) = shared.ready.peek().clone() else {
        return;
    };
    let mut problem = shared.problem;
    dioxus::core::spawn_forever(async move {
        let sharing = async { ready.hub.files(&account).await?.sharing(&id).await }.await;
        match sharing {
            Ok(sharing) => {
                if let Some(link) = sharing.link {
                    send::copy(shared, &link.url, "The link is copied.");
                } else {
                    shared.go(Page::Share(account, id));
                    shared.say("There is no link yet. Turn it on under Link.");
                }
            }
            Err(why) => problem.set(Some(why.to_string())),
        }
    });
}

/// Opens a copy of a file in the user's program for it.
fn open(shared: Shared, here: &Here) {
    let here = here.clone();
    shared.act(
        "Opened a copy that can only be read. To change the file, download it and upload it again.",
        async move |ready: Ready| {
            let path = ready.copy_to_open(&here.account.id, &here.item).await?;
            if app_ui::desktop::open(&path.to_string_lossy()) {
                Ok(())
            } else {
                Err(Problem::Local("there is no program to open it".to_owned()))
            }
        },
    );
}

/// "Download", which a browser does itself.
#[component]
pub fn Download(items: Vec<Here>, #[props(default)] version: Option<String>) -> Element {
    let shared = Shared::use_it();
    if use_platform() == Platform::Web {
        let href = send::address(&items, version.as_deref(), false);
        return rsx! {
            a { class: "button", href, download: "",
                Picture { icon: Icon::Download }
                "Download"
            }
        };
    }
    rsx! {
        Button {
            label: "Download",
            icon: Icon::Download,
            onclick: move |()| send::download(shared, &items, version.as_deref()),
        }
    }
}

/// "Open", for what can be opened here.
#[component]
fn Open(here: Here) -> Element {
    let shared = Shared::use_it();
    let platform = use_platform();
    match here.item.kind {
        Kind::Folder => rsx! {
            Button {
                label: "Open",
                look: Look::Primary,
                onclick: move |()| {
                    shared.go(Page::Folder(here.account.id.clone(), Some(here.item.id.clone())));
                },
            }
        },
        Kind::Document | Kind::Spreadsheet => {
            let Some(href) = web_page(shared, &here) else {
                return rsx! {};
            };
            rsx! {
                LinkButton { label: "Open", look: Look::Primary, href }
            }
        }
        Kind::File if platform == Platform::Desktop => rsx! {
            Button { label: "Open", look: Look::Primary, onclick: move |()| open(shared, &here) }
        },
        Kind::File if Preview::of(&here.item).is_some() => {
            let href = send::address(std::slice::from_ref(&here), None, true);
            rsx! {
                LinkButton { label: "Open", look: Look::Primary, href }
            }
        }
        Kind::File => rsx! {},
    }
}

#[component]
pub fn Detail(here: Here, siblings: Vec<Here>, in_trash: bool) -> Element {
    let shared = Shared::use_it();
    let item = here.item.clone();
    let is_shown_folder = siblings.is_empty();
    rsx! {
        section { class: "detail page", "aria-label": "{item.name}",
            div { class: "heading",
                Picture { icon: icon(&item) }
                h2 { "{item.name}" }
                if in_trash {
                    Button {
                        label: "Restore",
                        look: Look::Primary,
                        icon: Icon::Restore,
                        onclick: {
                            let here = here.clone();
                            move |()| restore(shared, std::slice::from_ref(&here))
                        },
                    }
                    Button {
                        label: "Delete forever",
                        look: Look::Danger,
                        onclick: {
                            let here = here.clone();
                            move |()| shared.ask(Question::DeleteForever(vec![here.clone()]))
                        },
                    }
                } else {
                    if !is_shown_folder {
                        Open { here: here.clone() }
                    }
                    if matches!(item.kind, Kind::File | Kind::Folder) {
                        Download { items: vec![here.clone()] }
                    }
                    Button {
                        label: "Share",
                        icon: Icon::Share,
                        onclick: {
                            let (account, id) = (here.account.id.clone(), item.id.clone());
                            move |()| shared.go(Page::Share(account.clone(), id.clone()))
                        },
                    }
                    More { here: here.clone() }
                }
            }
            if !item.verified {
                p { class: "box", "Drive could not prove who made this item. Open it only if you expected it." }
            }
            if item.kind != Kind::Folder && !in_trash {
                Shown { here: here.clone() }
            }
            if siblings.len() > 1 {
                Neighbours { here: here.clone(), siblings }
            }
            Facts { here, in_trash }
        }
    }
}

/// The further actions for one item.
#[component]
fn More(here: Here) -> Element {
    let shared = Shared::use_it();
    let one = || here.clone();
    let is_file = here.item.kind == Kind::File;
    let has_versions = has(here.account.service, Feature::Versions);
    // Something shared with the account, at its top: it can be left, but not
    // renamed, moved or deleted.
    let is_others = here.item.parent.is_none();
    rsx! {
        Menu { label: "More",
            if !is_others {
                MenuEntry {
                    label: "Rename",
                    onclick: { let here = one(); move |()| shared.ask(Question::Rename(here.clone())) },
                }
                MenuEntry {
                    label: "Move to folder",
                    onclick: { let here = one(); move |()| shared.ask(Question::Send(vec![here.clone()], true)) },
                }
            }
            if matches!(here.item.kind, Kind::File | Kind::Folder) {
                if !is_others {
                    MenuEntry {
                        label: "Make a copy",
                        onclick: { let here = one(); move |()| make_copy(shared, &here) },
                    }
                }
                MenuEntry {
                    label: if is_others { "Save a copy" } else { "Copy to folder or account" },
                    onclick: { let here = one(); move |()| shared.ask(Question::Send(vec![here.clone()], false)) },
                }
            }
            MenuEntry {
                label: "Copy link",
                onclick: { let here = one(); move |()| copy_link(shared, &here) },
            }
            if is_file && has_versions {
                MenuEntry {
                    label: "Version history",
                    onclick: {
                        let here = one();
                        move |()| shared.go(Page::Versions(here.account.id.clone(), here.item.id.clone()))
                    },
                }
            }
            if is_others {
                MenuEntry {
                    label: "Leave shared item",
                    danger: true,
                    onclick: { let here = one(); move |()| shared.ask(Question::Leave(here.clone())) },
                }
            } else {
                MenuEntry {
                    label: "Delete",
                    danger: true,
                    onclick: { let here = one(); move |()| delete(shared, &here) },
                }
            }
        }
    }
}

/// Trashes an item, and leaves it first if it is the folder that is shown.
fn delete(shared: Shared, here: &Here) {
    let page = shared.page.peek().clone();
    if let (Page::Folder(account, Some(open)), Some(parent)) = (page, &here.item.parent)
        && open == here.item.id
    {
        shared.go(Page::Folder(account, Some(parent.clone())));
    }
    trash(shared, std::slice::from_ref(here));
}

/// A copy beside the original, with a number.
fn make_copy(shared: Shared, here: &Here) {
    let (Some(ready), Some(folder)) = (shared.ready.peek().clone(), here.item.parent.clone())
    else {
        return;
    };
    let _ = ready.transfers.start(Job::Copy {
        account: here.account.id.clone(),
        item: here.item.clone(),
        to: here.account.id.clone(),
        folder,
        if_taken: IfTaken::KeepBoth,
        then_trash: false,
    });
    shared.say("Copying.");
}

#[component]
fn Neighbours(here: Here, siblings: Vec<Here>) -> Element {
    let mut shared = Shared::use_it();
    let files: Vec<Here> = siblings
        .into_iter()
        .filter(|one| !one.item.is_folder())
        .collect();
    let Some(at) = files.iter().position(|one| one.key() == here.key()) else {
        return rsx! {};
    };
    let before = at.checked_sub(1).and_then(|at| files.get(at)).cloned();
    let after = files.get(at + 1).cloned();
    rsx! {
        div { class: "buttons",
            Button {
                label: "Previous file",
                disabled: before.is_none(),
                onclick: move |()| shared.picked.set(before.iter().cloned().collect()),
            }
            Button {
                label: "Next file",
                disabled: after.is_none(),
                onclick: move |()| shared.picked.set(after.iter().cloned().collect()),
            }
        }
    }
}

#[component]
fn Facts(here: Here, in_trash: bool) -> Element {
    let item = here.item.clone();
    let mut show_checksum = use_signal(|| false);
    let place = use_loaded({
        let here = here.clone();
        move |ready| {
            let here = here.clone();
            async move {
                let files = ready.hub.files(&here.account.id).await?;
                let above = files.above(&here.item.id).await?;
                let mut names = vec![here.account.title()];
                for folder in above {
                    let top = folder.id == files.top();
                    names.push(if top {
                        "My files".to_owned()
                    } else {
                        folder.name
                    });
                }
                Ok(names.join(" / "))
            }
        }
    });
    let place = match &*place.read() {
        Some(Ok(place)) => place.clone(),
        Some(Err(_)) => here.account.title(),
        None => "Loading…".to_owned(),
    };
    let size = if item.kind == Kind::File {
        "Size"
    } else {
        "Kind"
    };
    rsx! {
        dl { class: "facts",
            div { dt { "{size}" } dd { "{about(&item)}" } }
            div { dt { "Changed" } dd { "{words::time(item.changed)}" } }
            div { dt { "Created" } dd { "{words::time(item.created)}" } }
            if let Some(deleted) = item.deleted {
                div { dt { "Deleted" } dd { "{words::time(deleted)}" } }
            }
            if !in_trash {
                div { dt { "Place" } dd { "{place}" } }
                if item.shared {
                    SharedWith { here }
                }
            }
            if let Some(checksum) = item.checksum {
                div {
                    dt { "Checksum (SHA-1)" }
                    dd {
                        if show_checksum() {
                            "{checksum}"
                        } else {
                            Button { label: "Show", hint: "Show the checksum", onclick: move |()| show_checksum.set(true) }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SharedWith(here: Here) -> Element {
    let sharing = use_loaded(move |ready| {
        let (account, id) = (here.account.id.clone(), here.item.id.clone());
        async move { ready.hub.files(&account).await?.sharing(&id).await }
    });
    let text = match &*sharing.read() {
        Some(Ok(sharing)) => {
            let people = match sharing.people.len() {
                0 => String::new(),
                1 => "1 person".to_owned(),
                count => format!("{count} people"),
            };
            match (&sharing.link, people.is_empty()) {
                (Some(_), true) => "Anyone with the link".to_owned(),
                (Some(_), false) => format!("{people}, and anyone with the link"),
                (None, false) => people,
                (None, true) => return rsx! {},
            }
        }
        // Those who only got it may not see who else did.
        Some(Err(_)) => return rsx! {},
        None => "…".to_owned(),
    };
    rsx! {
        div { dt { "Shared with" } dd { "{text}" } }
    }
}

/// What the preview got.
#[derive(Clone)]
enum Content {
    Text(String),
    /// A picture's address.
    Picture(String),
    TooLarge,
}

/// The file itself, if the app can show it.
#[component]
fn Shown(here: Here) -> Element {
    rsx! {
        div { class: "preview", role: "region", "aria-label": "Preview", tabindex: "0",
            Inside { here, version: None }
        }
    }
}

/// What a file, or an older version of it, looks like.
#[component]
pub fn Inside(here: Here, version: Option<String>) -> Element {
    let platform = use_platform();
    let item = here.item.clone();
    let name = item.name.clone();
    let address = send::address(std::slice::from_ref(&here), version.as_deref(), true);
    let kind = Preview::of(&item);
    match (kind, platform) {
        (Some(Preview::Picture(_)), Platform::Web) => rsx! { img { src: address, alt: "{name}" } },
        (Some(Preview::Pdf), Platform::Web) => rsx! { iframe { src: address, title: "{name}" } },
        (Some(Preview::Audio(_)), Platform::Web) => rsx! {
            audio { src: address, controls: true, "aria-label": "{name}" }
        },
        (Some(Preview::Video(_)), Platform::Web) => rsx! {
            video { src: address, controls: true, "aria-label": "{name}" }
        },
        (Some(kind @ (Preview::Text | Preview::Picture(_))), _) => rsx! {
            Read { here, version, picture: match kind { Preview::Picture(media_type) => Some(media_type), _ => None } }
        },
        (Some(_), _) => rsx! { p { "Open it to see it in the program you use for it." } },
        (None, _) if matches!(item.kind, Kind::Document | Kind::Spreadsheet) => rsx! {
            p { "This document opens in the browser." }
        },
        (None, _) => rsx! {
            div {
                Thumbnail { here }
                p { "There is no preview for this kind of file." }
            }
        },
    }
}

/// Reads a file to show it.
#[component]
fn Read(here: Here, version: Option<String>, picture: Option<&'static str>) -> Element {
    let name = here.item.name.clone();
    let read = use_loaded(move |ready| {
        let (here, version) = (here.clone(), version.clone());
        async move {
            let most = if picture.is_some() {
                MOST_PICTURE
            } else {
                MOST_TEXT
            };
            if version.is_none() && here.item.size.is_some_and(|size| size > most) {
                return Ok(Content::TooLarge);
            }
            let files = ready.hub.files(&here.account.id).await?;
            let mut bytes = Vec::new();
            files
                .download(&here.item.id, version.as_deref(), &mut bytes)
                .await?;
            Ok(match picture {
                Some(media_type) => {
                    let text = base64::engine::general_purpose::STANDARD.encode(bytes);
                    Content::Picture(format!("data:{media_type};base64,{text}"))
                }
                None => Content::Text(String::from_utf8_lossy(&bytes).into_owned()),
            })
        }
    });
    match &*read.read() {
        None => rsx! { p { role: "status", "Loading…" } },
        Some(Err(problem)) => rsx! { p { role: "alert", "{problem}" } },
        Some(Ok(Content::TooLarge)) => {
            rsx! { p { "The file is too large to show here. Open or download it." } }
        }
        Some(Ok(Content::Text(text))) => rsx! { pre { "{text}" } },
        Some(Ok(Content::Picture(address))) => rsx! { img { src: "{address}", alt: "{name}" } },
    }
}

/// Several items at once. Only what all of them can do is offered.
#[component]
pub fn Several(picked: Vec<Here>, in_trash: bool) -> Element {
    let mut shared = Shared::use_it();
    let count = picked.len();
    let size: u64 = picked.iter().filter_map(|here| here.item.size).sum();
    let files = picked
        .iter()
        .all(|here| matches!(here.item.kind, Kind::File | Kind::Folder));
    let own = picked.iter().all(|here| here.item.parent.is_some());
    let with = |picked: &Vec<Here>| picked.clone();
    rsx! {
        section { class: "detail page", "aria-label": "Selected items",
            div { class: "heading",
                h2 { "{count} items selected" }
                Button { label: "Select none", onclick: move |()| shared.picked.set(Vec::new()) }
            }
            if size > 0 {
                p { class: "quiet", "The files among them take {words::size(size)}." }
            }
            div { class: "buttons",
                if in_trash {
                    Button {
                        label: "Restore",
                        look: Look::Primary,
                        icon: Icon::Restore,
                        onclick: { let picked = with(&picked); move |()| restore(shared, &picked) },
                    }
                    Button {
                        label: "Delete forever",
                        look: Look::Danger,
                        onclick: { let picked = with(&picked); move |()| shared.ask(Question::DeleteForever(picked.clone())) },
                    }
                } else {
                    if files {
                        Download { items: picked.clone() }
                        Button {
                            label: "Copy to folder or account",
                            icon: Icon::Copy,
                            onclick: { let picked = with(&picked); move |()| shared.ask(Question::Send(picked.clone(), false)) },
                        }
                    }
                    if own {
                        Button {
                            label: "Move to folder",
                            icon: Icon::Move,
                            onclick: { let picked = with(&picked); move |()| shared.ask(Question::Send(picked.clone(), true)) },
                        }
                        Button {
                            label: "Delete",
                            look: Look::Danger,
                            icon: Icon::Trash,
                            onclick: { let picked = with(&picked); move |()| trash(shared, &picked) },
                        }
                    }
                }
            }
            ul {
                for here in picked {
                    li { key: "{here.key()}", class: "line", "{here.item.name}" }
                }
            }
        }
    }
}
