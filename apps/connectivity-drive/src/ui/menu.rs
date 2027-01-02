//! What can be done with an item: the menu of its three dots, and of a
//! right-click.

use accounts_client::AccountInfo;
use dioxus::prelude::*;

use super::choosing::{ask_mount, can_rule, mounted, spot_of, unmount};
use super::load::{by_account, settle};
use super::{Here, Offer, Question, Said, Shared};
use crate::services::{Feature, has};
use crate::{Computer, Job, Kind, Spot};

/// Where a right-click was, if the menu is from one.
pub(super) type Pointer = Option<(f64, f64)>;

/// What a menu is for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Subject {
    /// An item, and whether it is in the trash.
    Item(Here, bool),
    Computer(AccountInfo, Computer),
    /// An account, on the first page.
    Account(AccountInfo),
}

impl Subject {
    pub(super) fn key(&self) -> String {
        match self {
            Self::Item(here, _) => here.key(),
            Self::Computer(account, computer) => format!("{}/{}", account.id, computer.id),
            Self::Account(account) => account.id.to_string(),
        }
    }
}

/// Puts items in the trash. That can be undone.
pub(super) fn trash(shared: Shared, items: &[Here]) {
    let groups = by_account(items);
    let text = match items {
        [one] => format!("{} is in the trash.", one.item.name),
        many => format!("{} items are in the trash.", many.len()),
    };
    let said = Said::offering(text, Offer::PutBack(items.to_vec()));
    shared.act(said, async move |drive| {
        for (account, ids) in groups {
            settle(drive.hub.files(&account.id).await?.trash(&ids).await?)?;
        }
        Ok(())
    });
}

/// Takes items out of the trash.
pub(super) fn restore(shared: Shared, items: &[Here]) {
    let groups = by_account(items);
    let text = match items {
        [one] => format!("{} is back where it was.", one.item.name),
        many => format!("{} items are back where they were.", many.len()),
    };
    shared.act(text, async move |drive| {
        for (account, ids) in groups {
            settle(drive.hub.files(&account.id).await?.restore(&ids).await?)?;
        }
        Ok(())
    });
}

/// Opens a file in the user's program for it. Its copy is deleted once it is
/// closed there. One that is on its way already is left alone.
pub(super) fn open(shared: Shared, here: &Here, version: Option<&str>) {
    let Some(drive) = shared.hub.peek().clone() else {
        return;
    };
    shared.hush();
    let job = Job::Open {
        account: here.account.id.clone(),
        item: here.item.clone(),
        version: version.map(ToOwned::to_owned),
    };
    let is_coming = drive
        .transfers
        .list()
        .iter()
        .any(|transfer| !transfer.status.is_over() && opens(&transfer.job, here, version));
    if !is_coming {
        let _ = drive.transfers.start(job);
    }
}

/// Whether this job opens this version of this file.
fn opens(job: &Job, here: &Here, wanted: Option<&str>) -> bool {
    matches!(job, Job::Open { account, item, version }
        if *account == here.account.id && item.id == here.item.id && version.as_deref() == wanted)
}

/// Copies the public link if there is one, else goes to where one is made.
fn copy_link(shared: Shared, here: &Here) {
    let here = here.clone();
    let Some(drive) = shared.hub.peek().clone() else {
        return;
    };
    let mut problem = shared.problem;
    dioxus::core::spawn_forever(async move {
        let sharing = async {
            let files = drive.hub.files(&here.account.id).await?;
            files.sharing(&here.item.id).await
        };
        match sharing.await {
            Ok(sharing) => {
                if let Some(link) = sharing.link {
                    shared.window.copy(&link.url, "The link is copied.");
                } else {
                    shared.ask(Question::Share(here));
                    shared.say("There is no link yet. Turn it on under Link.");
                }
            }
            Err(why) => problem.set(Some(why.to_string())),
        }
    });
}

/// Puts the menu beside its button or where the pointer was, inside the window,
/// and lets the arrow keys walk through it.
fn place(key: &str, at: Pointer) -> String {
    format!(
        "const [key, at] = {};
        const menu = document.getElementById('item-menu');
        const button = document.querySelector(`[data-key=\"${{CSS.escape(key)}}\"] [aria-expanded]`);
        const place = () => {{
            if (!menu.isConnected) {{ return removeEventListener('resize', place); }}
            const box = button?.getBoundingClientRect() ?? {{ right: 0, bottom: 0 }};
            const [x, y] = at ?? [box.right - menu.offsetWidth, box.bottom + 4];
            menu.style.left = Math.max(8, Math.min(x, innerWidth - menu.offsetWidth - 8)) + 'px';
            menu.style.top = Math.max(8, Math.min(y, innerHeight - menu.offsetHeight - 8)) + 'px';
        }};
        place();
        addEventListener('resize', place);
        const entries = [...menu.querySelectorAll('button, a')];
        entries[0]?.focus({{ preventScroll: true }});
        menu.addEventListener('keydown', (event) => {{
            const step = {{ ArrowDown: 1, ArrowUp: -1 }}[event.key];
            if (step) {{
                event.preventDefault();
                const next = entries.indexOf(document.activeElement) + step;
                entries.at(next % entries.length).focus();
            }} else if (event.key === 'Escape') {{
                button?.focus();
            }}
        }});",
        serde_json::json!([key, at])
    )
}

#[component]
pub fn ItemMenu(subject: Subject, at: Pointer) -> Element {
    let mut shared = Shared::use_it();
    let key = subject.key();
    let mut close = move || shared.menu.set(None);
    let (name, entries) = match subject {
        Subject::Item(here, in_trash) => (
            here.item.name.clone(),
            if in_trash {
                rsx! { InTrash { here } }
            } else {
                rsx! { OfItem { here } }
            },
        ),
        Subject::Computer(account, computer) => (
            computer.name.clone(),
            rsx! { OfComputer { account, computer } },
        ),
        Subject::Account(account) => (
            account.name.clone(),
            rsx! { OfSpot { spot: Spot::Account(account.id.clone()), name: account.name.clone(), is_folder: true } },
        ),
    };
    rsx! {
        div {
            class: "menu at",
            onkeydown: move |event| {
                if matches!(event.key(), Key::Escape | Key::Tab) {
                    close();
                }
            },
            div {
                class: "behind",
                onclick: move |_| close(),
                onwheel: move |_| close(),
                oncontextmenu: move |event| {
                    event.prevent_default();
                    close();
                },
            }
            ul {
                id: "item-menu",
                "aria-label": "Actions for {name}",
                onmounted: move |_| {
                    document::eval(&place(&key, at));
                },
                {entries}
            }
        }
    }
}

/// One action. It closes the menu.
#[component]
fn Action(label: String, onclick: EventHandler<()>, #[props(default)] danger: bool) -> Element {
    let mut shared = Shared::use_it();
    rsx! {
        li {
            button {
                r#type: "button",
                class: if danger { "danger" },
                onclick: move |event| {
                    event.stop_propagation();
                    shared.menu.set(None);
                    onclick.call(());
                },
                "{label}"
            }
        }
    }
}

#[component]
fn OfItem(here: Here) -> Element {
    let shared = Shared::use_it();
    let is_whole = matches!(here.item.kind, Kind::File | Kind::Folder);
    let has_versions = here.item.kind == Kind::File && has(here.account.service, Feature::Versions);
    // Something shared with the account, at its top: it can be left, but not
    // renamed, moved or deleted.
    let is_others = here.item.parent.is_none();
    let with = |action: fn(Shared, &Here)| {
        let here = here.clone();
        move |()| action(shared, &here)
    };
    rsx! {
        if !is_others {
            Action { label: "Share", onclick: with(|shared, here| shared.ask(Question::Share(here.clone()))) }
        }
        Action { label: "Copy link", onclick: with(copy_link) }
        if !is_others {
            Action { label: "Rename", onclick: with(|shared, here| shared.ask(Question::Rename(here.clone()))) }
            Action { label: "Move", onclick: with(|shared, here| shared.ask(Question::Send(vec![here.clone()], true))) }
        }
        if is_whole {
            Action { label: "Copy", onclick: with(|shared, here| shared.ask(Question::Send(vec![here.clone()], false))) }
        }
        if has_versions {
            Action { label: "Version history", onclick: with(|shared, here| shared.ask(Question::Versions(here.clone()))) }
        }
        Action { label: "Details", onclick: with(|shared, here| shared.ask(Question::Details(here.clone()))) }
        li { class: "line-between", role: "separator" }
        if can_rule(&here) {
            OfSpot { spot: spot_of(&here), name: here.item.name.clone(), is_folder: here.item.is_folder() }
            li { class: "line-between", role: "separator" }
        }
        if is_others {
            Action {
                label: "Leave shared item",
                danger: true,
                onclick: with(|shared, here| shared.ask(Question::Leave(here.clone()))),
            }
        } else {
            Action { label: "Delete", danger: true, onclick: with(|shared, here| trash(shared, std::slice::from_ref(here))) }
        }
    }
}

/// The download rule and the mount of something.
#[component]
fn OfSpot(spot: Spot, name: String, is_folder: bool) -> Element {
    let shared = Shared::use_it();
    let is_mounted = mounted(shared, &spot).is_some();
    let rule = (spot.clone(), name.clone());
    let mount = (spot.clone(), name);
    rsx! {
        Action { label: "Download rule", onclick: move |()| shared.ask(Question::Rule(vec![rule.clone()])) }
        Action {
            label: if is_mounted { "Change mount" } else { "Mount" },
            onclick: move |()| ask_mount(shared, mount.0.clone(), mount.1.clone(), is_folder),
        }
        if is_mounted {
            Action { label: "Unmount", onclick: move |()| unmount(shared, &spot) }
        }
    }
}

#[component]
fn InTrash(here: Here) -> Element {
    let shared = Shared::use_it();
    let with = |action: fn(Shared, &Here)| {
        let here = here.clone();
        move |()| action(shared, &here)
    };
    rsx! {
        Action { label: "Restore", onclick: with(|shared, here| restore(shared, std::slice::from_ref(here))) }
        Action { label: "Details", onclick: with(|shared, here| shared.ask(Question::Details(here.clone()))) }
        li { class: "line-between", role: "separator" }
        Action {
            label: "Delete forever",
            danger: true,
            onclick: with(|shared, here| shared.ask(Question::DeleteForever(vec![here.clone()]))),
        }
    }
}

#[component]
fn OfComputer(account: AccountInfo, computer: Computer) -> Element {
    let shared = Shared::use_it();
    let with = |question: fn(AccountInfo, Computer) -> Question| {
        let (account, computer) = (account.clone(), computer.clone());
        move |()| shared.ask(question(account.clone(), computer.clone()))
    };
    rsx! {
        Action { label: "Rename computer", onclick: with(Question::RenameComputer) }
        Action { label: "Remove computer", danger: true, onclick: with(Question::RemoveComputer) }
    }
}
