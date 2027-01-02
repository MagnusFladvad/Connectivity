//! The questions the app asks, one at a time.

use accounts_client::AccountInfo;
use app_ui::parts::{Button, Dialog, Icon, Look, Picture, TextField};
use dioxus::prelude::*;

use super::ask::{MountDialog, RuleDialog};
use super::detail::Details;
use super::load::{by_account, settle};
use super::manage::Versions;
use super::share::SharePage;
use super::upload::Upload;
use super::{Here, Page, Shared, hands, upload};
use crate::{Computer, IfTaken, ItemId, Job, Problem, Spot};

/// What the app asks.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Question {
    Upload,
    NewFolder,
    Rename(Here),
    /// Everything about an item. This and the next two only show something.
    Details(Here),
    Share(Here),
    Versions(Here),
    /// Copy these somewhere, or move them if true.
    Send(Vec<Here>, bool),
    DeleteForever(Vec<Here>),
    Leave(Here),
    /// Files of this computer go somewhere; they are moved if true.
    Put(Vec<std::path::PathBuf>, bool),
    /// A name was taken, in this transfer.
    Taken(u64),
    RenameComputer(AccountInfo, Computer),
    RemoveComputer(AccountInfo, Computer),
    StopSharing(Here),
    /// The download rule of these, with their names. Of none: a new rule.
    Rule(Vec<(Spot, String)>),
    /// Where this is mounted, with its name and whether it is a folder. Without
    /// one, something is picked.
    Mount(Option<(Spot, String, bool)>),
}

#[component]
pub fn Dialogs(question: Question) -> Element {
    match question {
        Question::Upload => rsx! { Upload {} },
        Question::NewFolder => rsx! { NewFolder {} },
        Question::Details(here) => rsx! { Details { here } },
        Question::Share(here) => rsx! { SharePage { here } },
        Question::Versions(here) => rsx! { Versions { here } },
        Question::Rename(here) => rsx! { Rename { here } },
        Question::Send(items, moves) => rsx! { SendTo { items, moves } },
        Question::DeleteForever(items) => rsx! { DeleteForever { items } },
        Question::Leave(here) => rsx! { Leave { here } },
        Question::Put(places, moves) => rsx! { Put { places, moves } },
        Question::Taken(id) => rsx! { Taken { key: "{id}", id } },
        Question::RenameComputer(account, computer) => {
            rsx! { RenameComputer { account, computer } }
        }
        Question::RemoveComputer(account, computer) => {
            rsx! { RemoveComputer { account, computer } }
        }
        Question::StopSharing(here) => rsx! { StopSharing { here } },
        Question::Rule(items) => rsx! { RuleDialog { items } },
        Question::Mount(one) => rsx! { MountDialog { one } },
    }
}

pub(super) fn close(mut shared: Shared) {
    shared.problem.set(None);
    shared.chosen.set(Vec::new());
    shared.question.set(None);
}

/// A folder of an account, chosen in a dialog.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Target {
    pub account: AccountInfo,
    /// The folders from the top to the chosen one. Empty: the top.
    folders: Vec<(ItemId, String)>,
}

impl Target {
    /// The folder that is shown. Else the top of this account, or of the
    /// first one.
    pub fn near(shared: Shared, account: Option<&AccountInfo>) -> Option<Self> {
        let first = || shared.accounts.peek().first().cloned();
        let account = shared
            .account_here()
            .or_else(|| account.cloned())
            .or_else(first)?;
        let folder = shared.folder.peek().clone();
        // The top of something shared has nothing above it, but is not the
        // account's own top.
        let is_named = matches!(&*shared.page.peek(), Page::Folder(_, Some(_)));
        let folders = folder
            .filter(|here| {
                here.account.id == account.id && (here.item.parent.is_some() || is_named)
            })
            .map(|here| (here.item.id, here.item.name));
        Some(Self {
            account,
            folders: folders.into_iter().collect(),
        })
    }

    /// The folder that is open, if the page is one.
    pub fn open(shared: Shared) -> Option<Self> {
        let is_open = matches!(&*shared.page.peek(), Page::Folder(..));
        (is_open && shared.folder.peek().is_some())
            .then(|| Self::near(shared, None))
            .flatten()
    }

    /// The top of an account.
    pub fn top(account: &AccountInfo) -> Self {
        Self {
            account: account.clone(),
            folders: Vec::new(),
        }
    }

    pub fn of(folder: &Here) -> Self {
        Self {
            account: folder.account.clone(),
            folders: vec![(folder.item.id.clone(), folder.item.name.clone())],
        }
    }

    /// Where a rule or a mount for it belongs.
    pub fn spot(&self) -> Spot {
        let id = self.account.id.clone();
        match self.folders.last() {
            Some((folder, _)) => Spot::Item(id, folder.clone()),
            None => Spot::Account(id),
        }
    }

    /// The name of the folder alone.
    pub fn short_name(&self) -> String {
        let folder = self.folders.last().map(|(_, name)| name.clone());
        folder.unwrap_or_else(|| self.account.title())
    }

    pub fn name(&self) -> String {
        let account = self.account.title();
        match self.folders.last() {
            Some((_, name)) => format!("{account}: {name}"),
            None => account,
        }
    }

    pub async fn folder(&self, drive: &crate::Drive) -> Result<ItemId, Problem> {
        match self.folders.last() {
            Some((id, _)) => Ok(id.clone()),
            None => Ok(drive.hub.files(&self.account.id).await?.top()),
        }
    }
}

/// Chooses an account and a folder in it.
#[component]
pub(super) fn PickFolder(target: Signal<Option<Target>>) -> Element {
    let shared = Shared::use_it();
    let mut target = target;
    let accounts = shared.accounts.read().clone();
    let folders = shared.use_loaded(move |drive| {
        let target = target();
        async move {
            let Some(target) = target else {
                return Ok(Vec::new());
            };
            let folder = target.folder(&drive).await?;
            let files = drive.hub.files(&target.account.id).await?;
            let mut inside = files.list(&folder).await?;
            inside.retain(crate::Item::is_folder);
            inside.sort_by_key(|item| item.name.to_lowercase());
            Ok(inside)
        }
    });
    let Some(now) = target() else {
        return rsx! {};
    };
    let several = accounts.len() > 1;
    rsx! {
        if several {
            div { class: "field",
                label { r#for: "target-account", "Account" }
                select {
                    class: "input",
                    id: "target-account",
                    onchange: {
                        let accounts = accounts.clone();
                        move |event: FormEvent| {
                            let chosen = accounts.iter().find(|a| a.id.0 == event.value());
                            target.set(chosen.map(|account| Target {
                                account: account.clone(),
                                folders: Vec::new(),
                            }));
                        }
                    },
                    for account in accounts.clone() {
                        option { key: "{account.id}", value: "{account.id}", selected: account.id == now.account.id, "{account.title()}" }
                    }
                }
            }
        }
        p { role: "status", "Folder: " strong { "{now.name()}" } }
        div { class: "folders", role: "group", "aria-label": "Folders",
            if !now.folders.is_empty() {
                button {
                    r#type: "button",
                    onclick: move |_| {
                        if let Some(target) = target.write().as_mut() {
                            // One that was opened from a page has nothing above
                            // it here: that leads to the top.
                            target.folders.pop();
                        }
                    },
                    Picture { icon: Icon::Up }
                    "Back"
                }
            }
            match &*folders.read() {
                None => rsx! { p { "Loading…" } },
                Some(Err(problem)) => rsx! { p { role: "alert", "{problem}" } },
                Some(Ok(inside)) if inside.is_empty() => rsx! { p { class: "quiet", "No folders in it." } },
                Some(Ok(inside)) => rsx! {
                    for item in inside.clone() {
                        button {
                            key: "{item.id}",
                            r#type: "button",
                            onclick: move |_| {
                                if let Some(target) = target.write().as_mut() {
                                    target.folders.push((item.id.clone(), item.name.clone()));
                                }
                            },
                            Picture { icon: Icon::Folder }
                            "{item.name}"
                        }
                    }
                },
            }
        }
    }
}

#[component]
fn NewFolder() -> Element {
    let shared = Shared::use_it();
    let target = use_signal(move || Target::near(shared, None));
    let mut name = use_signal(String::new);
    let make = move |()| {
        let Some(target) = target() else {
            return;
        };
        let name = name();
        shared.act("The folder is made.", async move |drive| {
            let folder = target.folder(&drive).await?;
            let files = drive.hub.files(&target.account.id).await?;
            files.create_folder(&folder, &name).await.map(|_| ())
        });
        close(shared);
    };
    let place = target.read().as_ref().map(Target::name).unwrap_or_default();
    rsx! {
        Dialog {
            title: "New folder",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Make folder", look: Look::Primary, onclick: make }
            },
            TextField {
                label: "Name of the folder",
                value: name(),
                focus: true,
                hint: "In {place}",
                oninput: move |text| name.set(text),
                onenter: make,
            }
        }
    }
}

#[component]
fn Rename(here: Here) -> Element {
    let shared = Shared::use_it();
    let mut name = use_signal(|| here.item.name.clone());
    let rename = move |()| {
        let (account, id, name) = (here.account.id.clone(), here.item.id.clone(), name());
        shared.act("Renamed.", async move |drive| {
            drive.hub.files(&account).await?.rename(&id, &name).await
        });
        close(shared);
    };
    rsx! {
        Dialog {
            title: "Rename",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Rename", look: Look::Primary, onclick: rename.clone() }
            },
            TextField {
                label: "New name",
                value: name(),
                focus: true,
                oninput: move |text| name.set(text),
                onenter: rename,
            }
        }
    }
}

/// Copies or moves items to a folder. Between accounts, it says first what
/// doesn't come along.
#[component]
fn SendTo(items: Vec<Here>, moves: bool) -> Element {
    let shared = Shared::use_it();
    let target = use_signal({
        let account = items.first().map(|here| here.account.clone());
        move || Target::near(shared, account.as_ref())
    });
    let to = target
        .read()
        .as_ref()
        .map(|target| target.account.id.clone());
    let elsewhere = items
        .iter()
        .any(|here| Some(&here.account.id) != to.as_ref());
    let what = match items.as_slice() {
        [one] => one.item.name.clone(),
        many => format!("{} items", many.len()),
    };
    let title = if moves {
        format!("Move {what}")
    } else {
        format!("Copy {what}")
    };
    let start = move |()| {
        if let Some(target) = target() {
            close(shared);
            hands::send(shared, items.clone(), target, moves);
        }
    };
    rsx! {
        Dialog {
            title,
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: if moves { "Move here" } else { "Copy here" }, look: Look::Primary, onclick: start }
            },
            PickFolder { target }
            if elsewhere {
                p { class: "warning",
                    "To another account, only the files and folders themselves are copied. Older versions, sharing, links and online documents stay behind."
                    if moves {
                        " The original goes to the trash once everything is copied. Online documents stay where they are."
                    }
                }
            } else if !moves {
                p { class: "quiet", "Older versions, sharing and links are not copied." }
            }
        }
    }
}

#[component]
fn DeleteForever(items: Vec<Here>) -> Element {
    let shared = Shared::use_it();
    let title = match items.as_slice() {
        [one] => format!("Delete {} forever?", one.item.name),
        many => format!("Delete {} items forever?", many.len()),
    };
    let names: Vec<String> = items
        .iter()
        .take(10)
        .map(|here| here.item.name.clone())
        .collect();
    let more = items.len() - names.len();
    let delete = move |()| {
        // Only the items shown, never "everything in the trash".
        let groups = by_account(&items);
        shared.act("Deleted forever.", async move |drive| {
            for (account, ids) in groups {
                settle(
                    drive
                        .hub
                        .files(&account.id)
                        .await?
                        .delete_forever(&ids)
                        .await?,
                )?;
            }
            Ok(())
        });
        close(shared);
    };
    rsx! {
        Dialog {
            title,
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Delete forever", look: Look::Danger, onclick: delete }
            },
            p { "This can't be undone. All versions go too." }
            ul {
                for (at , name) in names.into_iter().enumerate() {
                    li { key: "{at}", "{name}" }
                }
                if more > 0 {
                    li { "and {more} more" }
                }
            }
        }
    }
}

#[component]
fn Leave(here: Here) -> Element {
    let shared = Shared::use_it();
    let name = here.item.name.clone();
    let leave = move |()| {
        let (account, id) = (here.account.id.clone(), here.item.id.clone());
        shared.go(Page::Shared);
        shared.act("It is not shared with you any more.", async move |drive| {
            drive.hub.files(&account).await?.leave(&id).await
        });
        close(shared);
    };
    rsx! {
        Dialog {
            title: "Leave {name}?",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Leave", look: Look::Danger, onclick: leave }
            },
            p { "You can't open it any more, unless the owner invites you again. Nothing is deleted for others." }
        }
    }
}

/// Asks where files of this computer go that were dragged or pasted on a page
/// that is no folder.
#[component]
fn Put(places: Vec<std::path::PathBuf>, moves: bool) -> Element {
    let shared = Shared::use_it();
    let target = use_signal(move || Target::near(shared, None));
    let names = places
        .iter()
        .map(|place| place.file_name().unwrap_or_default().to_string_lossy());
    let names: Vec<_> = names.collect();
    let what = hands::called(names.iter().map(|name| &**name));
    let verb = if moves { "Move" } else { "Copy" };
    let start = move |()| {
        if let Some(target) = target() {
            close(shared);
            upload::put(shared, places.clone(), target, moves);
        }
    };
    rsx! {
        Dialog {
            title: "{verb} {what}",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "{verb} here", look: Look::Primary, onclick: start }
            },
            PickFolder { target }
        }
    }
}

/// The answers when a name is taken.
#[component]
fn Taken(id: u64) -> Element {
    let mut shared = Shared::use_it();
    let mut for_all = use_signal(|| false);
    let transfers = shared.transfers.read();
    let Some(transfer) = transfers.iter().find(|one| one.id == id) else {
        return rsx! {};
    };
    let (name, batch) = (transfer.name.clone(), transfer.batch);
    let others = transfers
        .iter()
        .filter(|one| one.batch == batch && one.id != id && one.is_taken())
        .count();
    let is_here = matches!(transfer.job, Job::Download { .. });
    let (replace, hint) = if is_here {
        ("Replace", "Deletes the file that is there")
    } else {
        ("New version", "Keeps the old content as a version")
    };
    let mut again = move |choice| {
        let drive = shared.hub.peek().clone();
        if let Some(drive) = drive {
            if for_all() {
                drive.transfers.answer_all(batch, choice);
            } else {
                drive.transfers.try_again(id, Some(choice));
            }
            // Else the next question would be about what is answered.
            shared.transfers.set(drive.transfers.list());
        }
        close(shared);
    };
    rsx! {
        Dialog {
            title: "The name is taken",
            onclose: move |()| {
                // They stay as they are, and are asked about no more.
                shared.places.write().remove(&batch);
                close(shared);
                shared.say("Not finished. You can go on under Transfers.");
            },
            actions: rsx! {
                Button { label: "Skip", hint: "Leaves the new file out", onclick: move |()| again(IfTaken::Skip) }
                Button { label: replace, hint, onclick: move |()| again(IfTaken::Replace) }
                Button { label: "Keep both", hint: "Gives the new file a number", look: Look::Primary, onclick: move |()| again(IfTaken::KeepBoth) }
            },
            p { "There is already something called " strong { "{name}" } ", or something in it, in that folder." }
            if is_here {
                p { class: "quiet", "\"Replace\" puts the new file in the place of the one that is there." }
            } else {
                p { class: "quiet", "\"New version\" replaces the content of the file that is there, and keeps the old content as an older version." }
            }
            if others > 0 {
                label { class: "check",
                    input {
                        r#type: "checkbox",
                        checked: for_all(),
                        onchange: move |event| for_all.set(event.checked()),
                    }
                    if others == 1 {
                        "Do the same for the other one that is already there"
                    } else {
                        "Do the same for the other {others} that are already there"
                    }
                }
            }
        }
    }
}

#[component]
fn RenameComputer(account: AccountInfo, computer: Computer) -> Element {
    let shared = Shared::use_it();
    let mut name = use_signal(|| computer.name.clone());
    let rename = move |()| {
        let (account, id, name) = (account.id.clone(), computer.id.clone(), name());
        shared.act("Renamed.", async move |drive| {
            drive
                .hub
                .files(&account)
                .await?
                .rename_computer(&id, &name)
                .await
        });
        close(shared);
    };
    rsx! {
        Dialog {
            title: "Rename computer",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Rename", look: Look::Primary, onclick: rename.clone() }
            },
            TextField {
                label: "New name",
                value: name(),
                focus: true,
                oninput: move |text| name.set(text),
                onenter: rename,
            }
        }
    }
}

#[component]
fn RemoveComputer(account: AccountInfo, computer: Computer) -> Element {
    let shared = Shared::use_it();
    let name = computer.name.clone();
    let in_account = account.title();
    let remove = move |()| {
        let (account, id) = (account.id.clone(), computer.id.clone());
        shared.act("The computer is removed.", async move |drive| {
            drive.hub.files(&account).await?.remove_computer(&id).await
        });
        close(shared);
    };
    rsx! {
        Dialog {
            title: "Remove {name}?",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Remove computer", look: Look::Danger, onclick: remove }
            },
            p { "The copies of its folders in {in_account} are deleted for good. The files on the computer itself stay." }
        }
    }
}

#[component]
fn StopSharing(here: Here) -> Element {
    let shared = Shared::use_it();
    let name = here.item.name.clone();
    let stop = move |()| {
        let (account, id) = (here.account.id.clone(), here.item.id.clone());
        shared.act("Only you can open it now.", async move |drive| {
            drive.hub.files(&account).await?.stop_sharing(&id).await
        });
        close(shared);
    };
    rsx! {
        Dialog {
            title: "Stop sharing {name}?",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Stop sharing", look: Look::Danger, onclick: stop }
            },
            p { "Everyone loses access, and the link stops working. A new link has another address." }
        }
    }
}
