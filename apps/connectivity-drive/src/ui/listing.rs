//! A list of items, and what is picked in it (sketch drive-1).

use accounts_client::AccountInfo;
use app_ui::parts::{Button, Card, Icon, Line, LinkButton, Look, Picture, Weight};
use app_ui::words;
use base64::Engine;
use dioxus::prelude::*;

use super::detail::{Detail, Several};
use super::load::{Loaded, load, use_loaded};
use super::{Here, Order, Page, Shared};
use crate::{Invitation, Item, Kind, SavedLink};

/// How many items are shown at first, and with each "Show more".
const AT_ONCE: usize = 300;
/// The same for tiles, which each may load a picture.
const TILES_AT_ONCE: usize = 60;

/// The icon of an item.
pub(super) fn icon(item: &Item) -> Icon {
    match item.kind {
        Kind::Folder => Icon::Folder,
        Kind::File
            if crate::preview::Preview::of(item)
                .is_some_and(|p| p.media_type().starts_with("image/")) =>
        {
            Icon::Image
        }
        _ => Icon::File,
    }
}

/// What an item is, in a few words.
pub(super) fn about(item: &Item) -> String {
    let what = match item.kind {
        Kind::Folder => "Folder".to_owned(),
        Kind::Document => "Document".to_owned(),
        Kind::Spreadsheet => "Spreadsheet".to_owned(),
        Kind::File => item.size.map_or_else(|| "File".to_owned(), words::size),
    };
    if item.shared {
        format!("{what}. Shared")
    } else {
        what
    }
}

fn toggle(mut shared: Shared, here: &Here) {
    let mut picked = shared.picked.write();
    match picked.iter().position(|one| one.key() == here.key()) {
        Some(at) => drop(picked.remove(at)),
        None => picked.push(here.clone()),
    }
}

/// What a click on an item does: a folder opens, a file is picked.
fn click(mut shared: Shared, here: &Here, in_trash: bool) {
    if here.item.is_folder() && !in_trash {
        let id = here.item.id.clone();
        shared.go(Page::Folder(here.account.id.clone(), Some(id)));
    } else {
        shared.picked.set(vec![here.clone()]);
    }
}

#[component]
pub fn Listing(page: ReadSignal<Page>) -> Element {
    let mut shared = Shared::use_it();
    let loaded = use_loaded(move |ready| load(ready, page()));
    // What is picked stays picked, as it is now; what is gone isn't.
    use_effect(move || {
        let loaded = loaded.read();
        let Some(Ok(loaded)) = &*loaded else {
            return;
        };
        shared.folder.set(loaded.folder.clone());
        let before = shared.picked.peek().clone();
        let mut now = before.clone();
        now.retain_mut(|picked| {
            let found = loaded.items().find(|here| here.key() == picked.key());
            if let Some(found) = found {
                picked.clone_from(found);
            }
            found.is_some()
        });
        if now != before {
            shared.picked.set(now);
        }
    });
    let in_folder = matches!(page(), Page::Folder(..));
    let in_trash = matches!(page(), Page::Trash(_) | Page::Deleted);
    let answer = loaded.read();
    let loaded = match &*answer {
        None => {
            return rsx! {
                div { class: "page", role: "status", p { "Loading…" } }
            };
        }
        Some(Err(problem)) => {
            return rsx! {
                div { class: "page", role: "alert",
                    Card { title: "Can't show this", weight: Weight::Danger,
                        p { "{problem}" }
                        div { class: "buttons",
                            Button { label: "Try again", icon: Icon::Refresh, onclick: move |()| shared.refresh() }
                            Button { label: "Go back", onclick: move |()| shared.back() }
                        }
                    }
                }
            };
        }
        Some(Ok(loaded)) => {
            let mut loaded = loaded.clone();
            // Search and the newest have an order of their own.
            if !matches!(
                page(),
                Page::Search(_) | Page::Recent | Page::Deleted | Page::Trash(_)
            ) {
                loaded.sort((shared.order)());
            }
            loaded
        }
    };
    let items: Vec<Here> = loaded.items().cloned().collect();
    let picked = shared.picked.read().clone();
    // With nothing picked, the folder itself is shown, except the top one.
    let folder = loaded
        .folder
        .clone()
        .filter(|here| here.item.parent.is_some());
    let name = loaded
        .crumbs
        .last()
        .map(|(name, _)| name.clone())
        .unwrap_or_default();
    rsx! {
        div { class: "split",
            section { class: "list", "aria-label": "{name}",
                Head { loaded: loaded.clone(), sortable: in_folder, items: items.clone() }
                for (account , problem) in loaded.failed.clone() {
                    p { class: "page", role: "alert", "{account}: {problem}" }
                }
                for (account , invitation) in loaded.invitations.clone() {
                    InvitationCard { key: "{invitation.id}", account, invitation }
                }
                if items.is_empty() {
                    p { class: "page quiet", role: "status",
                        if in_folder { "This folder is empty." } else { "Nothing here." }
                    }
                } else {
                    for (title , items) in loaded.groups.clone() {
                        if let Some(title) = title {
                            h3 { class: "group", "{title}" }
                            if items.is_empty() {
                                p { class: "page quiet", "Nothing here." }
                            }
                        }
                        Items { items, in_trash, several_accounts: page().account().is_none() }
                    }
                }
                if !loaded.links.is_empty() {
                    h3 { class: "group", "Saved links" }
                    for (account , link) in loaded.links.clone() {
                        SavedLinkLine { key: "{link.id}", account, link }
                    }
                }
            }
            match picked.as_slice() {
                [] => match folder {
                    Some(here) => rsx! {
                        Detail { key: "{here.key()}", here, siblings: Vec::new(), in_trash }
                    },
                    None => rsx! {
                        Nothing { page: page(), items }
                    },
                },
                [one] => rsx! {
                    Detail { key: "{one.key()}{one.item.changed}", here: one.clone(), siblings: items, in_trash }
                },
                _ => rsx! {
                    Several { picked, in_trash }
                },
            }
        }
    }
}

/// The part for one item while none is picked.
#[component]
fn Nothing(page: Page, items: Vec<Here>) -> Element {
    let shared = Shared::use_it();
    let trash = match &page {
        Page::Trash(id) if !items.is_empty() => shared.account(id),
        _ => None,
    };
    rsx! {
        section { class: "detail page", "aria-label": "Details",
            p { class: "quiet", "Choose a file to see it here. Tick several to use them together." }
            if let Some(account) = trash {
                div { class: "buttons",
                    Button {
                        label: "Empty the trash of {account.title()}",
                        look: Look::Danger,
                        onclick: move |()| shared.ask(super::Question::DeleteForever(items.clone())),
                    }
                }
            }
        }
    }
}

/// Where the list is, and how it is shown.
#[component]
fn Head(loaded: Loaded, sortable: bool, items: Vec<Here>) -> Element {
    let mut shared = Shared::use_it();
    let picked = shared.picked.read().len();
    let all = !items.is_empty() && picked == items.len();
    let accounts = shared.accounts.read().clone();
    let here = shared.page.read().account().cloned();
    let tiles = (shared.tiles)();
    // With several accounts, a choice of account starts the path.
    let switch = here.filter(|_| sortable && accounts.len() > 1);
    let mut crumbs = loaded.crumbs;
    if switch.is_some() && crumbs.len() > 1 {
        crumbs.remove(0);
    }
    rsx! {
        div { class: "bar",
            if let Some(here) = switch {
                select {
                    class: "input",
                    "aria-label": "Account",
                    onchange: move |event| {
                        let id = accounts_client::AccountId(event.value());
                        shared.go(Page::Folder(id, None));
                    },
                    for account in accounts {
                        option { key: "{account.id}", value: "{account.id}", selected: account.id == here, "{account.title()}" }
                    }
                }
            }
            nav { "aria-label": "Place",
                ol { class: "crumbs",
                    for (at , (name , page)) in crumbs.into_iter().enumerate() {
                        li { key: "{at}",
                            if let Some(page) = page {
                                button { r#type: "button", onclick: move |_| shared.go(page.clone()), "{name}" }
                            } else {
                                h2 { "aria-current": "page", "{name}" }
                            }
                        }
                    }
                }
            }
        }
        div { class: "bar",
            label { class: "check",
                input {
                    r#type: "checkbox",
                    checked: all,
                    onchange: move |_| shared.picked.set(if all { Vec::new() } else { items.clone() }),
                }
                span { "Select all" }
            }
            if sortable {
                select {
                    class: "input push",
                    "aria-label": "Sort by",
                    onchange: move |event| {
                        shared.order.set(match event.value().as_str() {
                            "name" => Order::Name,
                            "size" => Order::Size,
                            _ => Order::Changed,
                        });
                    },
                    option { value: "changed", selected: (shared.order)() == Order::Changed, "Date changed" }
                    option { value: "name", selected: (shared.order)() == Order::Name, "Name" }
                    option { value: "size", selected: (shared.order)() == Order::Size, "Size" }
                }
            }
            div { class: if sortable { "choices" } else { "choices push" }, role: "group", "aria-label": "Show as",
                for (name , on) in [("List", !tiles), ("Grid", tiles)] {
                    button {
                        key: "{name}",
                        class: "button bare",
                        r#type: "button",
                        "aria-pressed": if on { "true" } else { "false" },
                        onclick: move |_| shared.tiles.set(name == "Grid"),
                        "{name}"
                    }
                }
            }
        }
    }
}

#[component]
fn Items(items: Vec<Here>, in_trash: bool, several_accounts: bool) -> Element {
    let shared = Shared::use_it();
    let tiles = (shared.tiles)();
    let at_once = if tiles { TILES_AT_ONCE } else { AT_ONCE };
    let mut pages = use_signal(|| 1_usize);
    let shown = pages() * at_once;
    let more = items.len().saturating_sub(shown);
    rsx! {
        ul { class: if tiles { "tiles" },
            for here in items.into_iter().take(shown) {
                li { key: "{here.key()}", class: if tiles { "tile" } else { "item" },
                    if tiles {
                        Tile { here, in_trash }
                    } else {
                        Row { here, in_trash, several_accounts }
                    }
                }
            }
        }
        if more > 0 {
            div { class: "page",
                Button { label: "Show more ({more} left)", onclick: move |()| pages += 1 }
            }
        }
    }
}

#[component]
fn Tick(here: Here) -> Element {
    let shared = Shared::use_it();
    let checked = shared
        .picked
        .read()
        .iter()
        .any(|one| one.key() == here.key());
    rsx! {
        input {
            r#type: "checkbox",
            "aria-label": "Select {here.item.name}",
            checked,
            onchange: move |_| toggle(shared, &here),
        }
    }
}

#[component]
fn Row(here: Here, in_trash: bool, several_accounts: bool) -> Element {
    let shared = Shared::use_it();
    let item = &here.item;
    let current = shared
        .picked
        .read()
        .iter()
        .any(|one| one.key() == here.key());
    let mut about = about(item);
    if several_accounts {
        about = format!("{}. {about}", here.account.title());
    }
    // The day that the list goes by.
    let day = words::day(match item.deleted {
        Some(deleted) => deleted,
        None if *shared.page.read() == Page::Recent => item.touched,
        None => item.changed,
    });
    let name = item.name.clone();
    let icon = icon(item);
    rsx! {
        Tick { here: here.clone() }
        button {
            class: "row",
            r#type: "button",
            "aria-label": "{name}",
            "aria-current": if current { "true" },
            onclick: move |_| click(shared, &here, in_trash),
            Picture { icon }
            strong { "{name}" }
            span { class: "quiet", "{day}" }
            span { class: "quiet", "{about}" }
        }
    }
}

#[component]
fn Tile(here: Here, in_trash: bool) -> Element {
    let shared = Shared::use_it();
    let current = shared
        .picked
        .read()
        .iter()
        .any(|one| one.key() == here.key());
    let name = here.item.name.clone();
    let about = about(&here.item);
    let (ticked, clicked) = (here.clone(), here.clone());
    rsx! {
        button {
            r#type: "button",
            "aria-label": "{name}",
            "aria-current": if current { "true" },
            onclick: move |_| click(shared, &clicked, in_trash),
            span { class: "picture", Thumbnail { here } }
            strong { "{name}" }
            span { class: "quiet", "{about}" }
        }
        Tick { here: ticked }
    }
}

/// The small picture of a file, else its icon.
#[component]
pub fn Thumbnail(here: Here) -> Element {
    let shared = Shared::use_it();
    let icon = icon(&here.item);
    let picture = use_resource(move || {
        let here = here.clone();
        async move {
            let ready = shared.ready.peek().clone()?;
            if !here.item.has_thumbnail {
                return None;
            }
            let files = ready.hub.files(&here.account.id).await.ok()?;
            let bytes = files.thumbnail(&here.item.id).await.ok()??;
            data_url(&bytes)
        }
    });
    let url = picture.read().clone().flatten();
    rsx! {
        if let Some(url) = url {
            img { src: "{url}", alt: "" }
        } else {
            Picture { icon }
        }
    }
}

/// A thumbnail's bytes as an address. Its type comes from the bytes.
fn data_url(bytes: &[u8]) -> Option<String> {
    let kind = match bytes {
        [0xff, 0xd8, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', ..] => "image/webp",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        _ => return None,
    };
    let text = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{kind};base64,{text}"))
}

#[component]
fn InvitationCard(account: AccountInfo, invitation: Invitation) -> Element {
    let shared = Shared::use_it();
    let answer = move |accept: bool| {
        let (account, id) = (account.id.clone(), invitation.id.clone());
        let done = if accept { "Accepted." } else { "Declined." };
        shared.act(done, async move |ready| {
            let files = ready.hub.files(&account).await?;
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
        div { class: "page",
            Card { title: "Invitation: {invitation.name}", weight: Weight::Strong,
                p { "{invitation.from} shares this {what} with you. You can {crate::described::role(invitation.role)} it." }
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
}

#[component]
fn SavedLinkLine(account: AccountInfo, link: SavedLink) -> Element {
    let shared = Shared::use_it();
    rsx! {
        div { class: "page",
            Line { label: link.name.clone(),
                LinkButton { label: "Open", href: link.url.clone() }
                Button {
                    label: "Forget",
                    hint: "Takes {link.name} off this list. The link still works.",
                    onclick: move |()| {
                        let (account, id) = (account.id.clone(), link.id.clone());
                        shared.act("The link is off the list.", async move |ready| {
                            ready.hub.files(&account).await?.remove_saved_link(&id).await
                        });
                    },
                }
            }
            if let Some(password) = &link.password {
                p { class: "quiet", "Password: {password}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::item;

    #[test]
    fn a_thumbnail_is_shown_only_as_a_picture() {
        let png = data_url(b"\x89PNG").expect("a picture");
        assert_eq!(png, "data:image/png;base64,iVBORw==");
        assert!(data_url(b"\xff\xd8\xff").is_some_and(|url| url.starts_with("data:image/jpeg")));
        assert!(data_url(b"RIFF").is_some_and(|url| url.starts_with("data:image/webp")));
        assert_eq!(data_url(b"<svg onload=x>"), None);
        assert_eq!(data_url(b""), None);
    }

    #[test]
    fn items_say_what_they_are() {
        let mut file = item("a.txt", Kind::File);
        assert_eq!(about(&file), "1 byte");
        file.size = None;
        file.shared = true;
        assert_eq!(about(&file), "File. Shared");
        assert_eq!(about(&item("a", Kind::Folder)), "Folder");
        assert_eq!(about(&item("a", Kind::Document)), "Document");
        assert_eq!(about(&item("a", Kind::Spreadsheet)), "Spreadsheet");
    }
}
