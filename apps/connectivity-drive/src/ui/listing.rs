//! A list of items (docs/sketches, Drive).

use accounts_client::AccountInfo;
use app_ui::parts::{Button, Card, Icon, Line, LinkButton, Look, Picture, Weight};
use app_ui::{Platform, use_platform, words};
use base64::Engine;
use dioxus::prelude::*;

use super::dialogs::Target;
use super::load::{load, use_loaded, web_page};
use super::menu::{self, Subject};
use super::{Here, Order, Page, Shared, hands, send};
use crate::preview::Preview;
use crate::{Invitation, Item, Job, Kind, SavedLink, Status};

/// How many items are shown at first, and with each "Show more".
const AT_ONCE: usize = 300;
/// The same for tiles, which each may load a picture.
const TILES_AT_ONCE: usize = 60;

/// The icon of an item.
pub(super) fn icon(item: &Item) -> Icon {
    match item.kind {
        Kind::Folder => Icon::Folder,
        Kind::File if Preview::of(item).is_some_and(|p| p.media_type().starts_with("image/")) => {
            Icon::Image
        }
        _ => Icon::File,
    }
}

/// What kind of thing an item is.
pub(super) fn kind(item: &Item) -> &'static str {
    match item.kind {
        Kind::Folder => "Folder",
        Kind::Document => "Document at the service",
        Kind::Spreadsheet => "Spreadsheet at the service",
        Kind::File => match Preview::of(item) {
            Some(Preview::Picture(_)) => "Picture",
            Some(Preview::Pdf) => "PDF",
            Some(Preview::Audio(_)) => "Sound",
            Some(Preview::Video(_)) => "Video",
            Some(Preview::Text) => "Text",
            None => "File",
        },
    }
}

/// Where a file is, if not only online.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Local {
    /// It is on its way: the transfer, how many percent have arrived, and what
    /// it is called.
    Coming(u64, u8, &'static str),
    /// A program has it open.
    Open,
}

/// Where this file is. It is followed as it changes.
pub(super) fn use_local(here: &Here) -> Memo<Option<Local>> {
    let shared = Shared::use_it();
    let (of, id) = (here.account.id.clone(), here.item.id.clone());
    use_memo(move || {
        let transfers = shared.transfers.read();
        let mut found = None;
        for transfer in transfers.iter() {
            let word = match &transfer.job {
                Job::Open {
                    account,
                    item,
                    version: None,
                } if *account == of && item.id == id => "Downloading",
                Job::Copy { account, item, .. } | Job::Download { account, item, .. }
                    if *account == of && item.id == id =>
                {
                    if transfer.job.moves() {
                        "Moving"
                    } else {
                        "Copying"
                    }
                }
                _ => continue,
            };
            match transfer.status {
                Status::Open => found = found.or(Some(Local::Open)),
                _ if transfer.status.is_over() => {}
                _ => found = Some(Local::Coming(transfer.id, transfer.percent(), word)),
            }
        }
        found
    })
}

pub(super) fn toggle(mut shared: Shared, here: &Here) {
    shared.anchor.set(Some(here.key()));
    let mut ticked = shared.ticked.write();
    match ticked.iter().position(|one| one.key() == here.key()) {
        Some(at) => drop(ticked.remove(at)),
        None => ticked.push(here.clone()),
    }
}

fn is_ticked(shared: Shared, here: &Here) -> bool {
    let ticked = shared.ticked.read();
    ticked.iter().any(|one| one.key() == here.key())
}

/// Whether the menu of this is open.
pub(super) fn has_menu(shared: Shared, key: &str) -> bool {
    let menu = shared.menu.read();
    menu.as_ref()
        .is_some_and(|(subject, _)| subject.key() == key)
}

/// What a press on an item does: a folder opens here, a file in the user's
/// program for it.
fn press(shared: Shared, here: &Here, in_trash: bool, platform: Platform) {
    let (account, id) = (here.account.id.clone(), here.item.id.clone());
    match here.item.kind {
        _ if in_trash => shared.say("It is in the trash. Restore it first."),
        Kind::Folder => shared.go(Page::Folder(account, Some(id))),
        // A browser follows the link itself.
        _ if platform == Platform::Web => {}
        Kind::File => menu::open(shared, here, None),
        Kind::Document | Kind::Spreadsheet => {
            if let Some(page) = web_page(shared, here) {
                let _ = platform.open(&page);
            }
        }
    }
}

/// Where a browser gets something from when its name is pressed.
fn address(shared: Shared, here: &Here) -> Option<String> {
    match here.item.kind {
        Kind::Folder => None,
        Kind::Document | Kind::Spreadsheet => web_page(shared, here),
        Kind::File => {
            let can_show = Preview::of(&here.item).is_some();
            let item = std::slice::from_ref(here);
            Some(send::address(item, None, can_show))
        }
    }
}

#[component]
pub fn Listing(page: ReadSignal<Page>) -> Element {
    let mut shared = Shared::use_it();
    let loaded = use_loaded(move |ready| load(ready, page()));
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
    let answer = loaded.read();
    let loaded = match &*answer {
        None => {
            return rsx! {
                div { class: "page",
                    p { role: "status", "Loading…" }
                    if matches!(page(), Page::Recent | Page::Search(_)) {
                        NamesRead {}
                    }
                }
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
            if let Some(order) = order {
                loaded.sort(order);
            }
            loaded
        }
    };
    let in_folder = matches!(page(), Page::Folder(..));
    let in_trash = page() == Page::Trash;
    let several_accounts = page().account().is_none();
    let items: Vec<Here> = loaded.items().cloned().collect();
    let name = loaded.crumbs.last().map(|(name, _)| name.clone());
    let is_empty = items.is_empty() && loaded.computers.is_none();
    let tiles = (shared.tiles)();
    rsx! {
        section { class: "files", "aria-label": name,
            Head { crumbs: loaded.crumbs.clone(), in_trash }
            for (account , problem) in loaded.failed.clone() {
                p { class: "page", role: "alert", "{account}: {problem}" }
            }
            for (account , invitation) in loaded.invitations.clone() {
                InvitationCard { key: "{invitation.id}", account, invitation }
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
                if !tiles {
                    Columns { items, several_accounts, order, sortable: page() != Page::Recent, in_trash }
                }
                for (title , items) in loaded.groups.clone() {
                    if let Some(title) = title {
                        h3 { class: "group", "{title}" }
                        if items.is_empty() {
                            p { class: "page quiet", "Nothing here." }
                        }
                    }
                    Items { items, in_trash, several_accounts, computers: loaded.computers.clone() }
                }
            }
            if !loaded.links.is_empty() {
                h3 { class: "group", "Saved links" }
                for (account , link) in loaded.links.clone() {
                    SavedLinkLine { key: "{link.id}", account, link }
                }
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
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let ready = shared.ready.peek().clone();
            let now = ready.and_then(|ready| ready.hub.names_read());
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

/// The way to this page: names, and the pages they lead to.
#[component]
pub fn Crumbs(crumbs: Vec<(String, Option<Page>)>) -> Element {
    let shared = Shared::use_it();
    rsx! {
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
}

/// Where the list is, how it is shown, and what can be done with what is
/// ticked.
#[component]
fn Head(crumbs: Vec<(String, Option<Page>)>, in_trash: bool) -> Element {
    let mut shared = Shared::use_it();
    let ticked = shared.ticked.read().clone();
    let tiles = (shared.tiles)();
    rsx! {
        div { class: "bar",
            Crumbs { crumbs }
            if ticked.is_empty() {
                Button {
                    label: "Refresh",
                    look: Look::Bare,
                    icon: Icon::Refresh,
                    icon_only: true,
                    onclick: move |()| shared.refresh(),
                }
                div { class: "choices", role: "group", "aria-label": "Show as",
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
            } else {
                Several { ticked, in_trash }
            }
        }
    }
}

/// What several items can do. Only what all of them can is offered.
#[component]
fn Several(ticked: Vec<Here>, in_trash: bool) -> Element {
    let mut shared = Shared::use_it();
    let on_web = use_platform() == Platform::Web;
    let count = ticked.len();
    let files = ticked
        .iter()
        .all(|here| matches!(here.item.kind, Kind::File | Kind::Folder));
    let own = ticked.iter().all(|here| here.item.parent.is_some());
    // One handler for each button, which has the items.
    let with = |action: fn(Shared, &[Here])| {
        let ticked = ticked.clone();
        move |()| action(shared, &ticked)
    };
    rsx! {
        strong { role: "status", "{count} selected" }
        if in_trash {
            Button { label: "Restore", icon: Icon::Restore, onclick: with(menu::restore) }
            Button {
                label: "Delete forever",
                look: Look::Danger,
                onclick: with(|shared, items| shared.ask(super::Question::DeleteForever(items.to_vec()))),
            }
        } else {
            if files && on_web {
                a { class: "button", href: send::address(&ticked, None, false), download: "",
                    Picture { icon: Icon::Download }
                    "Download"
                }
            }
            if files {
                Button {
                    label: "Copy",
                    icon: Icon::Copy,
                    onclick: with(|shared, items| shared.ask(super::Question::Send(items.to_vec(), false))),
                }
            }
            if own {
                Button {
                    label: "Move",
                    icon: Icon::Move,
                    onclick: with(|shared, items| shared.ask(super::Question::Send(items.to_vec(), true))),
                }
                Button { label: "Delete", look: Look::Danger, icon: Icon::Trash, onclick: with(menu::trash) }
            }
        }
        Button { label: "Clear", look: Look::Bare, onclick: move |()| shared.ticked.set(Vec::new()) }
    }
}

/// The names of the columns. A press sorts by one.
#[component]
fn Columns(
    items: Vec<Here>,
    several_accounts: bool,
    order: Option<Order>,
    sortable: bool,
    in_trash: bool,
) -> Element {
    let mut shared = Shared::use_it();
    let ticked = shared.ticked.read().len();
    let all = !items.is_empty() && ticked == items.len();
    let changed = if in_trash { "Deleted" } else { "Changed" };
    let sort = |label: &str, class: &str, by: Order| {
        let on = order == Some(by);
        rsx! {
            if sortable {
                button {
                    class,
                    r#type: "button",
                    title: "Sort by this",
                    "aria-pressed": if on { "true" } else { "false" },
                    onclick: move |_| shared.order.set(Some(by)),
                    "{label}"
                }
            } else {
                span { class, "{label}" }
            }
        }
    };
    rsx! {
        div { class: if several_accounts { "columns with-account" } else { "columns" },
            input {
                r#type: "checkbox",
                "aria-label": "Select all",
                checked: all,
                onchange: move |_| shared.ticked.set(if all { Vec::new() } else { items.clone() }),
            }
            span {}
            {sort("Name", "", Order::Name)}
            if several_accounts {
                span { class: "far", "Account" }
            }
            {sort(changed, "far", Order::Changed)}
            {sort("Size", "far", Order::Size)}
        }
    }
}

#[component]
fn Items(
    items: Vec<Here>,
    in_trash: bool,
    several_accounts: bool,
    computers: Option<AccountInfo>,
) -> Element {
    let shared = Shared::use_it();
    let tiles = (shared.tiles)();
    let at_once = if tiles { TILES_AT_ONCE } else { AT_ONCE };
    let mut pages = use_signal(|| 1_usize);
    let shown = pages() * at_once;
    let more = items.len().saturating_sub(shown);
    rsx! {
        ul { class: if tiles { "tiles" },
            if let Some(account) = computers {
                li {
                    class: if tiles { "tile" } else { "item" },
                    onclick: move |_| shared.go(Page::Computers(account.id.clone())),
                    if tiles {
                        div { class: "picture", Picture { icon: Icon::Computer } }
                    } else {
                        span {}
                        Picture { icon: Icon::Computer }
                    }
                    div { class: "name",
                        button { r#type: "button", "Computers" }
                    }
                }
            }
            for here in items.into_iter().take(shown) {
                Entry { key: "{here.key()}", here, in_trash, several_accounts, tiles }
            }
        }
        if more > 0 {
            div { class: "page",
                Button { label: "Show more ({more} left)", onclick: move |()| pages += 1 }
            }
        }
    }
}

/// One item, as a row or a tile.
#[component]
fn Entry(here: Here, in_trash: bool, several_accounts: bool, tiles: bool) -> Element {
    let mut shared = Shared::use_it();
    let platform = use_platform();
    let local = use_local(&here);
    let subject = Subject::Item(here.clone(), in_trash);
    let key = subject.key();
    let item = here.item.clone();
    // The day that the list goes by.
    let day = words::day(match item.deleted {
        Some(deleted) => deleted,
        None if *shared.page.read() == Page::Recent => item.touched,
        None => item.changed,
    });
    let size = item.size.map(words::size).unwrap_or_default();
    let account = several_accounts.then(|| here.account.title());
    let class = match (tiles, several_accounts) {
        (true, _) => "tile",
        (false, true) => "item with-account",
        (false, false) => "item",
    };
    let below = match local() {
        Some(Local::Open) => "On this computer".to_owned(),
        Some(Local::Coming(_, percent, word)) => format!("{word} {percent}%"),
        None => {
            let parts = [account.clone(), Some(day.clone()), Some(size.clone())];
            let parts = parts.into_iter().flatten().filter(|part| !part.is_empty());
            parts.collect::<Vec<_>>().join(", ")
        }
    };
    let href = (platform == Platform::Web && !in_trash)
        .then(|| address(shared, &here))
        .flatten();
    let ticked = is_ticked(shared, &here);
    let is_cut = shared
        .clip
        .read()
        .as_ref()
        .is_some_and(|clip| clip.moves && clip.items.iter().any(|one| one.key() == here.key()));
    let to = (item.is_folder() && !in_trash).then(|| Target::of(&here));
    rsx! {
        li {
            class,
            draggable: if in_trash || matches!(local(), Some(Local::Coming(..))) { "false" } else { "true" },
            "data-cut": if is_cut { "true" },
            "data-into": if to.is_some() { "{key}" },
            "data-into-name": if to.is_some() { "{item.name}" },
            ondragstart: {
                let here = here.clone();
                move |event| hands::drag(shared, &event, &here, platform)
            },
            ondragend: move |_| shared.dragging.set(Vec::new()),
            ondrop: move |event| {
                if let Some(to) = &to {
                    hands::dropped_on(shared, &event, to.clone());
                }
            },
            "data-key": "{key}",
            "data-ticked": if ticked { "true" },
            onclick: {
                let here = here.clone();
                move |event: MouseEvent| {
                    if !hands::select(shared, event.modifiers(), &here) {
                        press(shared, &here, in_trash, platform);
                    }
                }
            },
            oncontextmenu: {
                let subject = subject.clone();
                move |event: MouseEvent| {
                    event.prevent_default();
                    let at = event.client_coordinates();
                    shared.menu.set(Some((subject.clone(), Some((at.x, at.y)))));
                }
            },
            input {
                r#type: "checkbox",
                "aria-label": "Select {item.name}",
                checked: ticked,
                onclick: move |event| event.stop_propagation(),
                onchange: {
                    let here = here.clone();
                    move |_| toggle(shared, &here)
                },
            }
            if tiles {
                div { class: "picture",
                    if let Some(local) = local() {
                        Sign { local, name: item.name.clone() }
                    } else {
                        Thumbnail { here: here.clone() }
                    }
                }
            } else {
                Picture { icon: icon(&item) }
            }
            div { class: "name",
                if let Some(href) = href {
                    a { href, target: "_blank", rel: "noreferrer noopener", "{item.name}" }
                } else {
                    button { r#type: "button", "{item.name}" }
                }
                if !item.verified {
                    span { class: "badge", "Maker not proven" }
                }
                if !tiles {
                    span { class: "quiet near", "{below}" }
                }
            }
            if !tiles {
                if let Some(account) = account {
                    span { class: "quiet far", "{account}" }
                }
                if let Some(local) = local() {
                    div { class: "far wide", Sign { local, name: item.name.clone() } }
                } else {
                    span { class: "quiet far", "{day}" }
                    span { class: "quiet far", "{size}" }
                }
            }
            Dots { subject: subject.clone(), name: item.name.clone() }
        }
    }
}

/// The button with three dots, which opens the menu.
#[component]
pub fn Dots(subject: Subject, name: String) -> Element {
    let mut shared = Shared::use_it();
    rsx! {
        Button {
            label: "More",
            about: "for {name}",
            look: Look::Bare,
            icon: Icon::Dots,
            icon_only: true,
            expanded: has_menu(shared, &subject.key()),
            onclick: move |()| shared.menu.set(Some((subject.clone(), None))),
        }
    }
}

/// Whether a file is on its way or on this computer.
#[component]
fn Sign(local: Local, name: String) -> Element {
    let shared = Shared::use_it();
    match local {
        Local::Open => rsx! {
            span { class: "local",
                Picture { icon: Icon::OnComputer }
                "On this computer"
            }
        },
        Local::Coming(id, percent, word) => rsx! {
            span { class: "local",
                Ring { percent }
                "{word} {percent}%"
                Button {
                    label: "Stop",
                    about: "{word.to_lowercase()} {name}",
                    look: Look::Bare,
                    icon: Icon::Close,
                    icon_only: true,
                    onclick: move |()| {
                        if let Some(ready) = shared.ready.peek().as_ref() {
                            ready.transfers.cancel(id);
                        }
                    },
                }
            }
        },
    }
}

/// A ring that fills. The words beside it say the same.
#[component]
fn Ring(percent: u8) -> Element {
    rsx! {
        svg { class: "icon ring", view_box: "0 0 24 24", "aria-hidden": "true",
            circle { cx: "12", cy: "12", r: "9" }
            circle { cx: "12", cy: "12", r: "9", "pathLength": "100", stroke_dasharray: "{percent} 100" }
        }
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
    let to = account.title();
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
        for (name, of, said) in [
            ("a.txt", Kind::File, "Text"),
            ("a.pdf", Kind::File, "PDF"),
            ("a.bin", Kind::File, "File"),
            ("a", Kind::Folder, "Folder"),
            ("a", Kind::Document, "Document at the service"),
        ] {
            assert_eq!(kind(&item(name, of)), said);
        }
    }
}
