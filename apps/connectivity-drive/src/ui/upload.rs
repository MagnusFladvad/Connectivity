//! Adding files: chosen in a dialog, or dragged into the window.

use std::path::PathBuf;

use app_ui::parts::{Button, Dialog, Look};
use app_ui::{Platform, use_platform};
use dioxus::html::FileData;

use dioxus::prelude::*;

use super::dialogs::{PickFolder, Question, Target, close};
use super::{Page, Shared, hands, send};
use crate::{Backend, IfTaken, Job, Problem};

/// Starts uploading what was chosen or dragged in. A window knows where the
/// files are; a browser sends them first.
async fn start(
    shared: Shared,
    backend: &Backend,
    platform: Platform,
    target: &Target,
    chosen: Vec<PathBuf>,
    moves: bool,
) -> Result<(), Problem> {
    let ready = backend.ready().await?;
    let folder = target.folder(&ready).await?;
    let received = if platform == Platform::Web {
        Some(receive(backend).await?)
    } else if chosen.is_empty() {
        return Err(nothing());
    } else {
        None
    };
    let (name, paths) = received.map_or((None, chosen), |(name, paths)| (Some(name), paths));
    let jobs = paths.into_iter().map(|from| Job::Upload {
        from,
        account: target.account.id.clone(),
        folder: folder.clone(),
        if_taken: IfTaken::Ask,
        then_delete: moves,
    });
    let batch = hands::start(shared, &ready, jobs.collect(), target.short_name());
    if let (Some(name), Some(batch)) = (name, batch) {
        keep_until_done(backend.clone(), ready.transfers.clone(), name, batch);
    }
    Ok(())
}

/// Starts moving or copying files of this computer to a folder.
pub(super) fn put(shared: Shared, places: Vec<PathBuf>, target: Target, moves: bool) {
    let backend = consume_context::<Backend>();
    launch(shared, backend, Platform::Desktop, places, target, moves);
}

fn launch(
    shared: Shared,
    backend: Backend,
    platform: Platform,
    places: Vec<PathBuf>,
    target: Target,
    moves: bool,
) {
    shared.quiet();
    let mut problem = shared.problem;
    dioxus::core::spawn_forever(async move {
        let started = start(shared, &backend, platform, &target, places, moves);
        if let Err(why) = started.await {
            problem.set(Some(why.to_string()));
        }
    });
}

fn nothing() -> Problem {
    Problem::Other("Choose a file or a folder first.".to_owned())
}

pub(super) fn paths(files: &[FileData]) -> Vec<PathBuf> {
    files.iter().map(FileData::path).collect()
}

/// Takes what is dragged or pasted into the window. It goes `into` a folder that
/// it was let go over, else to the one that is open; on other pages, a dialog
/// asks where.
pub(super) fn dropped(
    mut shared: Shared,
    backend: Backend,
    platform: Platform,
    places: Vec<PathBuf>,
    into: Option<Target>,
    moves: bool,
) {
    if places.is_empty() || shared.accounts.peek().is_empty() {
        return;
    }
    let question = shared.question.peek().clone();
    match question {
        None => {
            if let Some(target) = into.or_else(|| Target::open(shared)) {
                launch(shared, backend, platform, places, target, moves);
            } else if platform == Platform::Desktop {
                shared.ask(Question::Put(places, moves));
            } else {
                shared.chosen.set(places);
                shared.ask(Question::Upload);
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
    let backend = use_context::<Backend>();
    let platform = use_platform();
    use_future({
        let backend = backend.clone();
        move || {
            let backend = backend.clone();
            async move {
                let mut names = send::dropped_names(platform);
                while let Ok((files, into)) = names.recv::<(Vec<PathBuf>, Option<String>)>().await {
                    // A window gets the files themselves, below.
                    if platform == Platform::Web {
                        let into = into.and_then(|key| Target::called(shared, &key));
                        dropped(shared, backend.clone(), platform, files, into, false);
                    }
                }
            }
        }
    });
    let place = match (&*shared.page.read(), &*shared.folder.read()) {
        (Page::Folder(_, Some(_)), Some(folder)) => Some(folder.item.name.clone()),
        (Page::Folder(..), Some(folder)) => Some(folder.account.title()),
        _ => None,
    };
    rsx! {
        div {
            class: "drop-zone",
            "data-place": place,
            ondragenter: move |_| {
                if platform == Platform::Desktop {
                    hands::tell_of_ctrl(shared.is_told_of_ctrl);
                }
            },
            ondrop: move |event| hands::dropped(shared, &event, None),
            {children}
            div { class: "drop-here", "aria-hidden": "true", div { strong {} small {} } }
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
            let started = start(shared, &backend, platform, &target, chosen, false).await;
            sending.set(false);
            match started {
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
fn keep_until_done(backend: Backend, transfers: crate::Transfers, name: String, batch: u64) {
    tokio::spawn(async move {
        let mut changed = transfers.watch();
        loop {
            let still = transfers
                .list()
                .iter()
                .any(|t| t.batch == batch && t.status != crate::Status::Done);
            if !still || changed.changed().await.is_err() {
                backend.forget(&name);
                return;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    });
}
