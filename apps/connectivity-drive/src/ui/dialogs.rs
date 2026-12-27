//! The questions the app asks, one at a time.

use std::path::PathBuf;

use accounts_client::AccountInfo;
use app_ui::parts::{Button, Dialog, Icon, Look, Picture, TextField};
use dioxus::prelude::*;

use super::detail::Details;
use super::load::{by_account, settle, use_loaded};
use super::manage::Versions;
use super::share::SharePage;
use super::{Here, Page, Shared, explorer, send};
use crate::{Backend, Computer, IfTaken, ItemId, Job, Problem};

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
    /// Which account to show in the file explorer.
    WhichAccount,
    /// Copy these somewhere, or move them if true.
    Send(Vec<Here>, bool),
    DeleteForever(Vec<Here>),
    Leave(Here),
    /// A name was taken: the transfer and the name.
    Taken(u64, String),
    RenameComputer(AccountInfo, Computer),
    RemoveComputer(AccountInfo, Computer),
    StopSharing(Here),
}

#[component]
pub fn Dialogs(question: Question) -> Element {
    match question {
        Question::Upload => rsx! { Upload {} },
        Question::NewFolder => rsx! { NewFolder {} },
        Question::Details(here) => rsx! { Details { here } },
        Question::Share(here) => rsx! { SharePage { here } },
        Question::Versions(here) => rsx! { Versions { here } },
        Question::WhichAccount => rsx! { WhichAccount {} },
        Question::Rename(here) => rsx! { Rename { here } },
        Question::Send(items, moves) => rsx! { SendTo { items, moves } },
        Question::DeleteForever(items) => rsx! { DeleteForever { items } },
        Question::Leave(here) => rsx! { Leave { here } },
        Question::Taken(id, name) => rsx! { Taken { id, name } },
        Question::RenameComputer(account, computer) => {
            rsx! { RenameComputer { account, computer } }
        }
        Question::RemoveComputer(account, computer) => {
            rsx! { RemoveComputer { account, computer } }
        }
        Question::StopSharing(here) => rsx! { StopSharing { here } },
    }
}

pub(super) fn close(mut shared: Shared) {
    shared.problem.set(None);
    shared.question.set(None);
}

/// A folder of an account, chosen in a dialog.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    account: AccountInfo,
    /// The folders from the top to the chosen one. Empty: the top.
    folders: Vec<(ItemId, String)>,
}

impl Target {
    /// The folder that is shown. Else the top of this account, or of the
    /// first one.
    fn near(shared: Shared, account: Option<&AccountInfo>) -> Option<Self> {
        let first = || shared.accounts.peek().first().cloned();
        let account = shared
            .account_here()
            .or_else(|| account.cloned())
            .or_else(first)?;
        let folder = shared.folder.peek().clone();
        let folders = folder
            .filter(|here| here.account.id == account.id && here.item.parent.is_some())
            .map(|here| (here.item.id, here.item.name));
        Some(Self {
            account,
            folders: folders.into_iter().collect(),
        })
    }

    fn name(&self) -> String {
        let account = self.account.title();
        match self.folders.last() {
            Some((_, name)) => format!("{account}: {name}"),
            None => account,
        }
    }

    async fn folder(&self, ready: &crate::Ready) -> Result<ItemId, Problem> {
        match self.folders.last() {
            Some((id, _)) => Ok(id.clone()),
            None => Ok(ready.hub.files(&self.account.id).await?.top()),
        }
    }
}

/// Chooses an account and a folder in it.
#[component]
fn PickFolder(target: Signal<Option<Target>>) -> Element {
    let shared = Shared::use_it();
    let mut target = target;
    let accounts = shared.accounts.read().clone();
    let folders = use_loaded(move |ready| {
        let target = target();
        async move {
            let Some(target) = target else {
                return Ok(Vec::new());
            };
            let folder = target.folder(&ready).await?;
            let files = ready.hub.files(&target.account.id).await?;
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

/// Uploads from a browser. The window has the file explorer for that.
#[component]
fn Upload() -> Element {
    let shared = Shared::use_it();
    let backend = use_context::<Backend>();
    let target = use_signal(move || Target::near(shared, None));
    let mut chosen = use_signal(Vec::<String>::new);
    let mut sending = use_signal(|| false);
    let mut mistake = use_signal(|| None::<String>);
    // A browser only tells the names. The files come through the page's own
    // route when the upload starts.
    use_effect(move || {
        spawn(async move {
            let mut names = send::chosen_names();
            while let Ok(now) = names.recv::<Vec<String>>().await {
                chosen.set(now);
            }
        });
    });
    let upload = move |()| {
        let Some(target) = target() else {
            return;
        };
        let backend = backend.clone();
        mistake.set(None);
        spawn(async move {
            let ready = match backend.ready().await {
                Ok(ready) => ready,
                Err(problem) => return mistake.set(Some(problem.to_string())),
            };
            let folder = match target.folder(&ready).await {
                Ok(folder) => folder,
                Err(problem) => return mistake.set(Some(problem.to_string())),
            };
            let start = |from| {
                ready.transfers.start(Job::Upload {
                    from,
                    account: target.account.id.clone(),
                    folder: folder.clone(),
                    if_taken: IfTaken::Ask,
                })
            };
            sending.set(true);
            let received = receive(&backend).await;
            sending.set(false);
            let (name, paths) = match received {
                Ok(received) => received,
                Err(problem) => return mistake.set(Some(problem.to_string())),
            };
            let ids: Vec<u64> = paths.into_iter().map(start).collect();
            keep_until_done(backend, ready.transfers.clone(), name, ids);
            shared.say("Uploading. See Transfers for how far it is.");
            close(shared);
        });
    };
    rsx! {
        Dialog {
            title: "Upload",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button {
                    label: if sending() { "Sending…" } else { "Start upload" },
                    look: Look::Primary,
                    disabled: sending(),
                    onclick: upload,
                }
            },
            for (id , label , folder) in [("upload-files", "Choose files", false), ("upload-folder", "Choose a folder", true)] {
                div { key: "{id}", class: "choose",
                    input {
                        id,
                        r#type: "file",
                        multiple: !folder,
                        directory: folder,
                        "webkitdirectory": if folder { "true" },
                        "data-upload": "true",
                    }
                    label { class: "button", r#for: id, "{label}" }
                }
            }
            if !chosen.read().is_empty() {
                ul { "aria-label": "Chosen",
                    for name in chosen.read().iter() {
                        li { key: "{name}", "{name}" }
                    }
                }
            }
            PickFolder { target }
            if let Some(mistake) = mistake() {
                p { role: "alert", "{mistake}" }
            }
        }
    }
}

/// Takes the chosen files from the browser. Returns the folder's name and what
/// is at its top.
async fn receive(backend: &Backend) -> Result<(String, Vec<PathBuf>), Problem> {
    let name = backend.receive()?;
    let taken = async {
        if send::send_chosen(&name).await? == 0 {
            return Err(Problem::Other(
                "Choose a file or a folder first.".to_owned(),
            ));
        }
        let folder = backend.received(&name).ok_or(Problem::Gone)?;
        let mut paths = Vec::new();
        for entry in std::fs::read_dir(folder.path())? {
            paths.push(entry?.path());
        }
        Ok(paths)
    };
    match taken.await {
        Ok(paths) => Ok((name, paths)),
        Err(problem) => {
            backend.forget(&name);
            Err(problem)
        }
    }
}

/// Keeps what a browser sent while it may still be needed: a failed upload can
/// be tried again.
fn keep_until_done(backend: Backend, transfers: crate::Transfers, name: String, ids: Vec<u64>) {
    tokio::spawn(async move {
        let mut changed = transfers.watch();
        loop {
            let still = transfers
                .list()
                .iter()
                .any(|t| ids.contains(&t.id) && t.status != crate::Status::Done);
            if !still || changed.changed().await.is_err() {
                backend.forget(&name);
                return;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    });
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
        shared.act("The folder is made.", async move |ready| {
            let folder = target.folder(&ready).await?;
            let files = ready.hub.files(&target.account.id).await?;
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
        shared.act("Renamed.", async move |ready| {
            ready.hub.files(&account).await?.rename(&id, &name).await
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
        let Some(target) = target() else {
            return;
        };
        let items = items.clone();
        let place = target.name();
        let stays = moves
            && items
                .iter()
                .all(|here| here.account.id == target.account.id);
        let done = if stays {
            format!("Moved to {place}.")
        } else {
            format!("On the way to {place}. See Transfers for how far it is.")
        };
        shared.act(done, async move |ready| {
            let folder = target.folder(&ready).await?;
            let (same, other): (Vec<Here>, Vec<Here>) = items
                .into_iter()
                .partition(|here| moves && here.account.id == target.account.id);
            for here in other {
                // A copy beside the original gets a number.
                let is_beside = here.item.parent.as_ref() == Some(&folder);
                let _ = ready.transfers.start(Job::Copy {
                    account: here.account.id,
                    item: here.item,
                    to: target.account.id.clone(),
                    folder: folder.clone(),
                    if_taken: if is_beside {
                        IfTaken::KeepBoth
                    } else {
                        IfTaken::Ask
                    },
                    then_trash: moves,
                });
            }
            for (account, ids) in by_account(&same) {
                settle(
                    ready
                        .hub
                        .files(&account.id)
                        .await?
                        .move_to(&ids, &folder)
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
                Button { label: if moves { "Move here" } else { "Copy here" }, look: Look::Primary, onclick: start }
            },
            PickFolder { target }
            if elsewhere {
                p { class: "box",
                    "To another account, only the files and folders themselves are copied. Older versions, sharing, links and online documents stay behind."
                    if moves {
                        " The original goes to the trash once everything is copied. If something stays behind, the original stays too."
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
        shared.act("Deleted forever.", async move |ready| {
            for (account, ids) in groups {
                settle(
                    ready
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

/// Asks which account to open in the file explorer.
#[component]
fn WhichAccount() -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    rsx! {
        Dialog {
            title: "Show which account?",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
            },
            for account in accounts {
                Button {
                    key: "{account.id}",
                    label: account.title(),
                    onclick: move |()| {
                        close(shared);
                        explorer::show_folder(shared, &account, None);
                    },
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
        shared.act("It is not shared with you any more.", async move |ready| {
            ready.hub.files(&account).await?.leave(&id).await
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

/// The answers when a name is taken.
#[component]
fn Taken(id: u64, name: String) -> Element {
    let shared = Shared::use_it();
    let again = move |choice| {
        if let Some(ready) = shared.ready.peek().as_ref() {
            ready.transfers.try_again(id, Some(choice));
        }
        close(shared);
    };
    rsx! {
        Dialog {
            title: "The name is taken",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Skip", hint: "Leaves the new file out", onclick: move |()| again(IfTaken::Skip) }
                Button { label: "New version", hint: "Keeps the old content as a version", onclick: move |()| again(IfTaken::Replace) }
                Button { label: "Keep both", hint: "Gives the new file a number", look: Look::Primary, onclick: move |()| again(IfTaken::KeepBoth) }
            },
            p { "There is already something called " strong { "{name}" } ", or something in it, in that folder." }
            p { class: "quiet", "\"New version\" replaces the content of the file that is there, and keeps the old content as an older version." }
        }
    }
}

#[component]
fn RenameComputer(account: AccountInfo, computer: Computer) -> Element {
    let shared = Shared::use_it();
    let mut name = use_signal(|| computer.name.clone());
    let rename = move |()| {
        let (account, id, name) = (account.id.clone(), computer.id.clone(), name());
        shared.act("Renamed.", async move |ready| {
            ready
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
        shared.act("The computer is removed.", async move |ready| {
            ready.hub.files(&account).await?.remove_computer(&id).await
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
        shared.act("Only you can open it now.", async move |ready| {
            ready.hub.files(&account).await?.stop_sharing(&id).await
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
