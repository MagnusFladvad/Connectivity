//! Adding files: chosen in a dialog, or dragged into the window.

use std::path::PathBuf;

use app_ui::parts::{Button, Dialog, Look};
use dioxus::html::FileData;
use dioxus::prelude::*;

use super::dialogs::{PickFolder, Question, Target, close};
use super::{Page, Shared, hands, send};
use crate::{Drive, IfTaken, Job, Problem};

/// Starts uploading files of this computer, or moving them.
async fn start(
    shared: Shared,
    drive: &Drive,
    target: &Target,
    places: Vec<PathBuf>,
    moves: bool,
) -> Result<(), Problem> {
    if places.is_empty() {
        return Err(Problem::other("Choose a file or a folder first."));
    }
    let folder = target.folder(drive).await?;
    let jobs = places.into_iter().map(|from| Job::Upload {
        from,
        account: target.account.id.clone(),
        folder: folder.clone(),
        if_taken: IfTaken::Ask,
        then_delete: moves,
    });
    hands::start(shared, drive, jobs.collect(), target.short_name());
    Ok(())
}

/// Starts moving or copying files of this computer to a folder.
pub(super) fn put(shared: Shared, places: Vec<PathBuf>, target: Target, moves: bool) {
    let Some(drive) = shared.hub.peek().clone() else {
        return;
    };
    shared.hush();
    dioxus::core::spawn_forever(async move {
        if let Err(why) = start(shared, &drive, &target, places, moves).await {
            shared.fail(why.to_string());
        }
    });
}

pub(super) fn paths(files: &[FileData]) -> Vec<PathBuf> {
    files.iter().map(FileData::path).collect()
}

/// Takes what is dragged or pasted into the window. It goes `into` a folder that
/// it was let go over, else to the one that is open; on other pages, a dialog
/// asks where.
pub(super) fn dropped(mut shared: Shared, places: Vec<PathBuf>, into: Option<Target>, moves: bool) {
    if places.is_empty() || shared.accounts.peek().is_empty() {
        return;
    }
    let question = shared.question.peek().clone();
    match question {
        None => {
            if let Some(target) = into.or_else(|| Target::open(shared)) {
                put(shared, places, target, moves);
            } else {
                shared.ask(Question::Put(places, moves));
            }
        }
        Some(Question::Upload) => shared.chosen.write().extend(places),
        Some(_) => {}
    }
}

/// Lets files be dragged anywhere into the window, and shows that they can be.
#[component]
pub(super) fn DropZone(children: Element) -> Element {
    let shared = Shared::use_it();
    use_hook(send::show_drags);
    let place = match (&*shared.page.read(), &*shared.folder.read()) {
        (Page::Folder(_, Some(_)), Some(folder)) => Some(folder.item.name.clone()),
        (Page::Folder(..), Some(folder)) => Some(folder.account.title()),
        _ => None,
    };
    rsx! {
        div {
            class: "drop-zone",
            "data-place": place,
            ondragenter: move |_| hands::tell_of_ctrl(shared.is_told_of_ctrl),
            ondrop: move |event| hands::dropped(shared, &event, None),
            {children}
            div { class: "drop-here", "aria-hidden": "true", div { strong {} small {} } }
        }
    }
}

#[component]
pub(super) fn Upload() -> Element {
    let mut shared = Shared::use_it();
    let target = use_signal(move || Target::near(shared, None));
    let mut mistake = use_signal(|| None::<String>);
    let pick = move |event: FormEvent| {
        shared.chosen.write().extend(paths(&event.files()));
    };
    let upload = move |()| {
        let Some(target) = target() else {
            return;
        };
        let Some(drive) = shared.hub.peek().clone() else {
            return;
        };
        mistake.set(None);
        let chosen = shared.chosen.peek().clone();
        spawn(async move {
            match start(shared, &drive, &target, chosen, false).await {
                Ok(()) => close(shared),
                Err(problem) => mistake.set(Some(problem.to_string())),
            }
        });
    };
    rsx! {
        Dialog {
            title: "Upload",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Start upload", look: Look::Primary, onclick: upload }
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
                        onchange: pick,
                    }
                    label { class: "button", r#for: id, "{label}" }
                }
            }
            p { class: "quiet", "Or drag them into the window." }
            if !shared.chosen.read().is_empty() {
                ul { class: "chosen", "aria-label": "Chosen",
                    for path in shared.chosen.read().iter() {
                        li { key: "{path.display()}", "{path.display()}" }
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
