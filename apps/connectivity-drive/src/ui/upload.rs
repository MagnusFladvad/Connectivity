//! Adding files: chosen in a dialog, or dragged into the window.

use std::path::PathBuf;

use app_ui::parts::{Button, Dialog, Look};
use app_ui::{Platform, use_platform};
use dioxus::html::{FileData, HasFileData};
use dioxus::prelude::*;

use super::dialogs::{PickFolder, Question, Target, close};
use super::{Page, Shared, send};
use crate::{Backend, IfTaken, Job, Problem};

/// Starts uploading what was chosen or dragged in. A window knows where the
/// files are; a browser sends them first.
async fn start(
    backend: &Backend,
    platform: Platform,
    target: &Target,
    chosen: Vec<PathBuf>,
) -> Result<(), Problem> {
    let ready = backend.ready().await?;
    let folder = target.folder(&ready).await?;
    let start = |from| {
        ready.transfers.start(Job::Upload {
            from,
            account: target.account.id.clone(),
            folder: folder.clone(),
            if_taken: IfTaken::Ask,
        })
    };
    if platform == Platform::Desktop {
        if chosen.is_empty() {
            return Err(nothing());
        }
        for path in chosen {
            let _ = start(path);
        }
    } else {
        let (name, paths) = receive(backend).await?;
        let ids: Vec<u64> = paths.into_iter().map(start).collect();
        keep_until_done(backend.clone(), ready.transfers.clone(), name, ids);
    }
    Ok(())
}

const STARTED: &str = "Uploading. See Transfers for how far it is.";

fn nothing() -> Problem {
    Problem::Other("Choose a file or a folder first.".to_owned())
}

fn paths(files: &[FileData]) -> Vec<PathBuf> {
    files.iter().map(FileData::path).collect()
}

/// Takes what is dragged into the window. On the page of a folder it goes into
/// that folder; elsewhere, the dialog asks where.
fn dropped(mut shared: Shared, backend: Backend, platform: Platform, files: Vec<PathBuf>) {
    if files.is_empty() || shared.accounts.peek().is_empty() {
        return;
    }
    let open = shared.question.peek().clone();
    let is_folder =
        matches!(&*shared.page.peek(), Page::Folder(..)) && shared.folder.peek().is_some();
    match open {
        None if is_folder => {
            let Some(target) = Target::near(shared, None) else {
                return;
            };
            shared.quiet();
            dioxus::core::spawn_forever(async move {
                match start(&backend, platform, &target, files).await {
                    Ok(()) => shared.say(STARTED),
                    Err(problem) => shared.problem.set(Some(problem.to_string())),
                }
            });
        }
        None => {
            shared.chosen.set(files);
            shared.ask(Question::Upload);
        }
        Some(Question::Upload) => shared.chosen.write().extend(files),
        Some(_) => {}
    }
}

/// Lets files be dragged anywhere into the window, and shows that they can be.
#[component]
pub(super) fn DropZone(children: Element) -> Element {
    let shared = Shared::use_it();
    let backend = use_context::<Backend>();
    let platform = use_platform();
    use_future({
        let backend = backend.clone();
        move || {
            let backend = backend.clone();
            async move {
                let mut names = send::dropped_names(platform);
                while let Ok(files) = names.recv::<Vec<PathBuf>>().await {
                    // A window gets the files themselves, below.
                    if platform == Platform::Web {
                        dropped(shared, backend.clone(), platform, files);
                    }
                }
            }
        }
    });
    let page = shared.page.read().clone();
    let into = match (&page, &*shared.folder.read()) {
        (Page::Folder(..), Some(folder)) if folder.item.parent.is_some() => {
            format!("Drop to upload to {}", folder.item.name)
        }
        (Page::Folder(..), Some(folder)) => format!("Drop to upload to {}", folder.account.title()),
        _ => "Drop to upload".to_owned(),
    };
    rsx! {
        div {
            class: "drop-zone",
            ondrop: move |event| {
                event.prevent_default();
                if platform == Platform::Desktop {
                    dropped(shared, backend.clone(), platform, paths(&event.files()));
                }
            },
            {children}
            div { class: "drop-here", "aria-hidden": "true", strong { "{into}" } }
        }
    }
}

#[component]
pub(super) fn Upload() -> Element {
    let mut shared = Shared::use_it();
    let backend = use_context::<Backend>();
    let platform = use_platform();
    let target = use_signal(move || Target::near(shared, None));
    let mut sending = use_signal(|| false);
    let mut mistake = use_signal(|| None::<String>);
    // A browser only tells the names. The files come through the page's own
    // route when the upload starts.
    use_effect(move || {
        if platform == Platform::Web {
            spawn(async move {
                let mut names = send::chosen_names();
                while let Ok(now) = names.recv::<Vec<PathBuf>>().await {
                    shared.chosen.set(now);
                }
            });
        }
    });
    let pick = move |event: FormEvent| {
        if platform == Platform::Desktop {
            shared.chosen.write().extend(paths(&event.files()));
        }
    };
    let upload = move |()| {
        let Some(target) = target() else {
            return;
        };
        let backend = backend.clone();
        mistake.set(None);
        let chosen = shared.chosen.peek().clone();
        spawn(async move {
            sending.set(true);
            let started = start(&backend, platform, &target, chosen).await;
            sending.set(false);
            match started {
                Ok(()) => {
                    close(shared);
                    shared.say(STARTED);
                }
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

/// Takes the chosen files from the browser. Returns the folder's name and what
/// is at its top.
async fn receive(backend: &Backend) -> Result<(String, Vec<PathBuf>), Problem> {
    let name = backend.receive()?;
    let taken = async {
        if send::send_chosen(&name).await? == 0 {
            return Err(nothing());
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
