//! Items as rows and as tiles: what each says of itself, and what a press on it
//! does.

use accounts_client::AccountInfo;
use app_ui::parts::{AccountTag, Button, Icon, Look, Picture, Status as StatusOf, StatusMark};
use app_ui::{Platform, words};
use base64::Engine;
use dioxus::prelude::*;

use super::choosing::{RuleButton, Trail, can_rule, mounted, rule_in, spot_of, use_trail};
use super::dialogs::Target;
use super::load::web_page;
use super::menu::{self, Subject};
use super::{Here, Order, Page, Shared, hands};
use crate::preview::Preview;
use crate::{Column, Item, Job, Kind, Status};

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

/// How a file is on this computer, if not only online.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Local {
    /// It is on its way: the transfer, how that goes, and in which words.
    Coming(u64, StatusOf, String),
    /// A program has it open.
    Open,
    /// It stays here.
    Kept,
}

impl Local {
    /// The mark for it.
    pub fn mark(&self) -> (StatusOf, String) {
        match self {
            Self::Coming(_, status, words) => (*status, words.clone()),
            Self::Open => (StatusOf::Here, "Open, on this computer".to_owned()),
            Self::Kept => (StatusOf::Here, StatusOf::Here.words()),
        }
    }
}

/// How this file is on this computer. It is followed as it changes.
pub(super) fn use_local(here: &Here) -> Memo<Option<Local>> {
    let shared = Shared::use_it();
    // What is shown in this place may become another file.
    let here = here.clone();
    let here = use_memo(use_reactive!(|here| here));
    use_memo(move || {
        let here = here.read();
        let (of, id) = (&here.account.id, &here.item.id);
        let transfers = shared.transfers.read();
        let mut found = None;
        for transfer in transfers.iter() {
            let doing = match &transfer.job {
                Job::Open {
                    account,
                    item,
                    version: None,
                } if account == of && item.id == *id => "Downloading",
                Job::Copy { account, item, .. } | Job::Download { account, item, .. }
                    if account == of && item.id == *id =>
                {
                    if transfer.job.moves() {
                        "Moving"
                    } else {
                        "Copying"
                    }
                }
                _ => continue,
            };
            let percent = transfer.percent();
            found = match transfer.status {
                Status::Open => found.or(Some(Local::Open)),
                Status::Waiting => Some(Local::Coming(
                    transfer.id,
                    StatusOf::Waiting,
                    StatusOf::Waiting.words(),
                )),
                Status::Paused => Some(Local::Coming(
                    transfer.id,
                    StatusOf::Paused,
                    format!("Paused {percent}%"),
                )),
                Status::Running => Some(Local::Coming(
                    transfer.id,
                    StatusOf::Going(percent),
                    format!("{doing} {percent}%"),
                )),
                Status::Done | Status::Failed(_) | Status::Cancelled => found,
            };
        }
        found.or_else(|| {
            let _ = shared.kept.read();
            let drive = shared.hub.peek().clone()?;
            let is_kept = here.item.kind == Kind::File && drive.kept.has(of, &here.item);
            is_kept.then_some(Local::Kept)
        })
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
fn press(shared: Shared, here: &Here, in_trash: bool) {
    let (account, id) = (here.account.id.clone(), here.item.id.clone());
    match here.item.kind {
        _ if in_trash => shared.say("It is in the trash. Restore it first."),
        Kind::Folder => shared.go(Page::Folder(account, Some(id))),
        Kind::File => menu::open(shared, here, None),
        Kind::Document | Kind::Spreadsheet => {
            if let Some(page) = web_page(shared, here) {
                let _ = Platform::Desktop.open(&page);
            }
        }
    }
}

/// The columns that a list has now, in the user's order. The one for the
/// account is only for lists of several.
fn columns(shared: Shared, several_accounts: bool) -> Vec<Column> {
    let choices = shared.choices.read();
    let columns = &choices.columns;
    let shown = columns.all().iter().filter(|(_, shown)| *shown);
    shown
        .map(|(column, _)| *column)
        .filter(|column| match column {
            Column::Account => several_accounts,
            Column::Rule | Column::Changed | Column::Size => true,
        })
        .collect()
}

/// The class that gives a column its width, and hides it where there is too
/// little room.
fn class(column: Column) -> &'static str {
    match column {
        Column::Account => "of-account",
        Column::Rule => "of-rule",
        Column::Changed => "of-changed",
        Column::Size => "of-size",
    }
}

/// The names of the columns. A press sorts by one.
#[component]
pub(super) fn Names(
    items: Vec<Here>,
    several_accounts: bool,
    order: Option<Order>,
    sortable: bool,
    in_trash: bool,
) -> Element {
    let mut shared = Shared::use_it();
    let ticked = shared.ticked.read().len();
    let all = !items.is_empty() && ticked == items.len();
    let called = |column: Column| match column {
        Column::Changed if in_trash => "Deleted",
        // Nothing in the trash has a rule.
        Column::Rule if in_trash => "",
        column => column.name(),
    };
    let sort = |label: &str, class: &str, by: Option<Order>| {
        rsx! {
            if let Some(by) = by.filter(|_| sortable) {
                button {
                    class,
                    r#type: "button",
                    title: "Sort by this",
                    "aria-pressed": if order == Some(by) { "true" } else { "false" },
                    onclick: move |_| shared.order.set(Some(by)),
                    "{label}"
                }
            } else {
                span { class, "{label}" }
            }
        }
    };
    rsx! {
        div { class: "columns",
            input {
                r#type: "checkbox",
                "aria-label": "Select all",
                checked: all,
                onchange: move |_| shared.ticked.set(if all { Vec::new() } else { items.clone() }),
            }
            span { class: "icon" }
            {sort("Name", "grow", Some(Order::Name))}
            for column in columns(shared, several_accounts) {
                {sort(called(column), class(column), match column {
                    Column::Changed => Some(Order::Changed),
                    Column::Size => Some(Order::Size),
                    Column::Account | Column::Rule => None,
                })}
            }
            span { class: "of-dots" }
        }
    }
}

#[component]
pub(super) fn Items(
    items: Vec<Here>,
    in_trash: bool,
    several_accounts: bool,
    /// The account, if it has computers and this is its top.
    #[props(default)]
    computers: Option<AccountInfo>,
    /// The way up from the folder that the items are in, if they are in one.
    #[props(default)]
    within: Trail,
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
                    class: if tiles { "tile" } else { "file" },
                    onclick: move |_| shared.go(Page::Computers(account.id.clone())),
                    if tiles {
                        div { class: "picture", Picture { icon: Icon::Computer } }
                    } else {
                        // It can't be ticked.
                        span { class: "tickless" }
                        Picture { icon: Icon::Computer }
                    }
                    div { class: "name",
                        button { r#type: "button", "Computers" }
                        div { class: "sub", StatusMark { status: StatusOf::Online } }
                    }
                }
            }
            for here in items.into_iter().take(shown) {
                Entry { key: "{here.key()}", here, in_trash, several_accounts, tiles, within: within.clone() }
            }
        }
        if more > 0 {
            div { class: "page buttons",
                Button { label: "Show more ({more} left)", onclick: move |()| pages += 1 }
            }
        }
    }
}

/// One item, as a row or a tile.
#[component]
fn Entry(
    here: Here,
    in_trash: bool,
    several_accounts: bool,
    tiles: bool,
    within: Trail,
) -> Element {
    let mut shared = Shared::use_it();
    let local = use_local(&here);
    let trail = use_trail(&here, &within).filter(|_| !in_trash && can_rule(&here));
    let mounted = mounted(shared, &spot_of(&here)).filter(|_| !in_trash);
    let shows_rule = shared.choices.read().columns.shows(Column::Rule);
    let subject = Subject::Item(here.clone(), in_trash);
    let key = subject.key();
    let item = here.item.clone();
    let ticked = is_ticked(shared, &here);
    let is_cut = shared
        .clip
        .read()
        .as_ref()
        .is_some_and(|clip| clip.moves && clip.items.iter().any(|one| one.key() == here.key()));
    let to = (item.is_folder() && !in_trash).then(|| Target::of(&here));
    let moves = matches!(local(), Some(Local::Coming(..)));
    let columns = columns(shared, several_accounts);
    rsx! {
        li {
            class: if tiles { "tile" } else { "file" },
            draggable: if in_trash || moves { "false" } else { "true" },
            "data-cut": if is_cut { "true" },
            "data-into": if to.is_some() { "{key}" },
            "data-into-name": if to.is_some() { "{item.name}" },
            ondragstart: {
                let here = here.clone();
                move |event| hands::drag(shared, &event, &here)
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
                        press(shared, &here, in_trash);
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
                div { class: "picture", Thumbnail { here: here.clone() } }
            } else {
                Picture { icon: icon(&item) }
            }
            div { class: "name",
                button { r#type: "button", "{item.name}" }
                div { class: "sub",
                    if !in_trash {
                        Sign { local: local(), name: item.name.clone() }
                    }
                    if let Some(mounted) = mounted {
                        span { class: "mounted", "{mounted}" }
                    }
                    if let Some(trail) = trail.clone().filter(|_| shows_rule) {
                        if tiles {
                            RuleButton { trail }
                        } else {
                            RuleNear { trail }
                        }
                    }
                    if !item.verified {
                        span { class: "badge", "Maker not proven" }
                    }
                    if several_accounts && (tiles || columns.contains(&Column::Account)) {
                        span { class: if tiles { "quiet" } else { "quiet near" }, "{shared.called(&here.account)}" }
                    }
                }
            }
            if !tiles {
                for column in columns {
                    Cell { key: "{column.name()}", here: here.clone(), column, trail: trail.clone() }
                }
            }
            Dots { subject: subject.clone(), name: item.name.clone() }
        }
    }
}

/// What a column says of an item.
#[component]
fn Cell(here: Here, column: Column, trail: Option<Trail>) -> Element {
    let shared = Shared::use_it();
    let item = &here.item;
    rsx! {
        span { class: class(column),
            match column {
                Column::Account => rsx! {
                    AccountTag { letters: shared.letters(&here.account.id), name: shared.called(&here.account) }
                },
                Column::Changed => {
                    // The day that the list goes by.
                    let day = words::day(match item.deleted {
                        Some(deleted) => deleted,
                        None if *shared.page.read() == Page::Recent => item.touched,
                        None => item.changed,
                    });
                    rsx! { "{day}" }
                }
                Column::Size => {
                    let size = item.size.map(words::size).unwrap_or_default();
                    rsx! { "{size}" }
                }
                Column::Rule => rsx! {
                    if let Some(trail) = trail {
                        RuleButton { trail }
                    }
                },
            }
        }
    }
}

/// The rule under the name, where there is no room for its column.
#[component]
fn RuleNear(trail: Trail) -> Element {
    let shared = Shared::use_it();
    let (rule, at) = rule_in(&shared.choices.read(), &trail);
    rsx! {
        span { class: "rule-near",
            "{rule.name()}"
            if at == 0 { " (own rule)" }
        }
    }
}

/// The button with three dots, which opens the menu.
#[component]
pub(super) fn Dots(subject: Subject, name: String) -> Element {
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

/// Whether an item is only online, on its way, or on this computer.
#[component]
fn Sign(local: Option<Local>, name: String) -> Element {
    let shared = Shared::use_it();
    let coming = match &local {
        Some(Local::Coming(id, ..)) => Some(*id),
        _ => None,
    };
    let (status, words) = local.map_or_else(
        || (StatusOf::Online, StatusOf::Online.words()),
        |local| local.mark(),
    );
    rsx! {
        StatusMark { status, words }
        if let Some(id) = coming {
            Button {
                label: "Stop",
                about: "{name}",
                look: Look::Bare,
                icon: Icon::Close,
                icon_only: true,
                onclick: move |()| {
                    if let Some(drive) = shared.hub.peek().as_ref() {
                        drive.transfers.cancel(id);
                    }
                },
            }
        }
    }
}

/// The small picture of a file, else its icon.
#[component]
fn Thumbnail(here: Here) -> Element {
    let shared = Shared::use_it();
    let icon = icon(&here.item);
    let picture = use_resource(move || {
        let here = here.clone();
        async move {
            let drive = shared.hub.peek().clone()?;
            if !here.item.has_thumbnail {
                return None;
            }
            let files = drive.hub.files(&here.account.id).await.ok()?;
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
