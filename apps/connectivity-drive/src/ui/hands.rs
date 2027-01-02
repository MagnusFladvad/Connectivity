//! Moving and copying: what the user drags, cuts, copies and pastes, here and
//! between this window and a file explorer.

use std::path::{Path, PathBuf};

use accounts_client::AccountId;
use app_ui::desktop::files;
use dioxus::html::HasFileData;
use dioxus::prelude::*;
use dioxus_desktop::DesktopContext;

use super::dialogs::Target;
use super::load::settle;
use super::{Here, Offer, Order, Page, Question, Said, Shared, menu, upload};
use crate::{Drive, IfTaken, Item, ItemId, Job, Kind, Problem};

/// What was cut or copied here.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Clip {
    pub items: Vec<Here>,
    pub moves: bool,
}

/// "3 items", or the name of a single one.
pub(super) fn called<'a>(mut names: impl ExactSizeIterator<Item = &'a str>) -> String {
    match (names.len(), names.next()) {
        (1, Some(one)) => one.to_owned(),
        (count, _) => format!("{count} items"),
    }
}

fn names(items: &[Here]) -> String {
    called(items.iter().map(|here| &*here.item.name))
}

/// Whether it may leave its place. What others share stays theirs.
fn may_go(here: &Here) -> bool {
    here.item.parent.is_some()
}

/// Whether there is a file of it outside the service.
fn is_file(here: &Here) -> bool {
    matches!(here.item.kind, Kind::File | Kind::Folder)
}

/// Starts transfers, and tells how they go until all of them are over. Returns
/// what they are called together.
pub(super) fn start(
    mut shared: Shared,
    drive: &Drive,
    jobs: Vec<Job>,
    place: String,
) -> Option<u64> {
    let moves = jobs.iter().any(Job::moves);
    let names: Vec<String> = jobs.iter().map(Job::name).collect();
    let what = called(names.iter().map(|name| &**name));
    let batch = drive.transfers.start_all(jobs)?;
    let doing = if moves { "Moving" } else { "Copying" };
    let text = format!("{doing} {what} to {place}.");
    shared.places.write().insert(batch, place);
    shared.say(Said::offering(text, Offer::Stop(batch, names.len() > 1)));
    Some(batch)
}

/// Moves or copies items to a folder of an account.
pub(super) fn send(shared: Shared, mut items: Vec<Here>, to: Target, moves: bool) {
    let Some(drive) = shared.hub.peek().clone() else {
        return;
    };
    shared.hush();
    let mut problem = shared.problem;
    dioxus::core::spawn_forever(async move {
        let sent = async {
            let folder = to.folder(&drive).await?;
            let files = drive.hub.files(&to.account.id).await?;
            let is_here = |here: &Here| here.account.id == to.account.id;
            if moves {
                // They are there already.
                items.retain(|here| !is_here(here) || here.item.parent.as_ref() != Some(&folder));
            }
            if items
                .iter()
                .any(|here| is_here(here) && here.item.is_folder())
            {
                let mut path = files.above(&folder).await?;
                path.push(files.item(&folder).await?);
                let inside = items.iter().find(|here| {
                    is_here(here) && path.iter().any(|above| above.id == here.item.id)
                });
                if let Some(here) = inside {
                    let name = &here.item.name;
                    return Err(Problem::other(format!("{name} can't go into itself.")));
                }
            }
            let (here, mut other): (Vec<Here>, Vec<Here>) = items.into_iter().partition(|here| {
                moves && is_here(here) && here.item.id.is_near(&folder) && may_go(here)
            });
            let mut arrived = Vec::new();
            if !here.is_empty() {
                let ids: Vec<ItemId> = here.iter().map(|here| here.item.id.clone()).collect();
                let mut rest = Vec::new();
                for (id, result) in files.move_to(&ids, &folder).await? {
                    let Some(one) = here.iter().find(|here| here.item.id == id) else {
                        continue;
                    };
                    match result {
                        Ok(()) => arrived.push(one.clone()),
                        // The user is asked what to do then.
                        Err(Problem::NameTaken { .. }) => other.push(one.clone()),
                        Err(problem) => rest.push((id, Err(problem))),
                    }
                }
                shared.refresh();
                settle(rest)?;
            }
            let place = to.short_name();
            if other.is_empty() {
                if !arrived.is_empty() {
                    let be = if arrived.len() == 1 { "is" } else { "are" };
                    let text = format!("{} {be} moved to {place}.", names(&arrived));
                    shared.say(Said::offering(text, Offer::MoveBack(arrived)));
                }
                return Ok(());
            }
            let jobs = other.into_iter().map(|here| Job::Copy {
                then_trash: moves && may_go(&here),
                // A copy beside the original gets a number.
                if_taken: if !moves && here.item.parent.as_ref() == Some(&folder) {
                    IfTaken::KeepBoth
                } else {
                    IfTaken::Ask
                },
                account: here.account.id,
                item: here.item,
                to: to.account.id.clone(),
                folder: folder.clone(),
            });
            start(shared, &drive, jobs.collect(), place);
            Ok(())
        };
        if let Err(why) = sent.await {
            problem.set(Some(why.to_string()));
        }
    });
}

/// Moves items back where they were.
pub(super) fn move_back(shared: Shared, items: &[Here]) {
    let items = items.to_vec();
    let be = if items.len() == 1 { "is" } else { "are" };
    let text = format!("{} {be} back.", names(&items));
    shared.act(text, async move |drive| {
        // All of them come from one page, which may be a search.
        for here in items {
            let Some(parent) = &here.item.parent else {
                continue;
            };
            let files = drive.hub.files(&here.account.id).await?;
            settle(
                files
                    .move_to(std::slice::from_ref(&here.item.id), parent)
                    .await?,
            )?;
        }
        Ok(())
    });
}

/// Moves or copies items to a folder of this computer.
fn take_out(shared: Shared, items: &[Here], folder: &Path, moves: bool) {
    let Some(drive) = shared.hub.peek().clone() else {
        return;
    };
    let mut problem = shared.problem;
    if !files::is_folder(folder) {
        problem.set(Some("Drop it in a folder on this computer.".to_owned()));
        return;
    }
    shared.hush();
    let (items, stay): (Vec<&Here>, Vec<&Here>) = items.iter().partition(|here| is_file(here));
    if let Some(one) = stay.first() {
        problem.set(Some(format!(
            "{} stays, because there is no file of it outside the service.",
            one.item.name
        )));
    }
    let jobs = items.into_iter().map(|here| Job::Download {
        account: here.account.id.clone(),
        item: here.item.clone(),
        version: None,
        to: folder.to_owned(),
        if_taken: IfTaken::Ask,
        merge: true,
        then_trash: moves && may_go(here),
    });
    let place = folder.file_name().unwrap_or(folder.as_os_str());
    let place = place.to_string_lossy().into_owned();
    start(shared, &drive, jobs.collect(), place);
}

/// Whether the page is in its window. Tests show it in a browser, where nothing
/// goes to other programs.
fn is_in_window() -> bool {
    try_consume_context::<DesktopContext>().is_some()
}

/// Gives items places for other programs.
fn hand_out(drive: &Drive, items: &[Here], moves: bool) -> Result<Vec<PathBuf>, Problem> {
    let mut places = Vec::new();
    for goes in [true, false] {
        let some: Vec<(AccountId, Item)> = items
            .iter()
            .filter(|here| is_file(here) && may_go(here) == goes)
            .map(|here| (here.account.id.clone(), here.item.clone()))
            .collect();
        if !some.is_empty() {
            places.extend(drive.handed.hand_out(&some, moves && goes)?);
        }
    }
    Ok(places)
}

/// What goes with an item that is dragged: everything that is selected, if it
/// is.
fn with(shared: Shared, here: &Here) -> Vec<Here> {
    let ticked = shared.ticked.peek().clone();
    if ticked.iter().any(|one| one.key() == here.key()) {
        ticked
    } else {
        vec![here.clone()]
    }
}

/// The user begins to drag an item.
pub(super) fn drag(mut shared: Shared, event: &DragEvent, here: &Here) {
    let items = with(shared, here);
    shared.dragging.set(items.clone());
    shared.dragged.set(items.clone());
    let keys: Vec<String> = items.iter().map(Here::key).collect();
    let held = serde_json::json!({ "keys": keys, "what": names(&items) });
    document::eval(&format!("window.driveHeld = {held};"));
    let drive = shared.hub.peek().clone();
    let Some(drive) = drive.filter(|_| is_in_window()) else {
        return;
    };
    let places = hand_out(&drive, &items, true).unwrap_or_else(|problem| {
        tracing::warn!(%problem, "only KDE's file managers can take files");
        Vec::new()
    });
    let what = names(&items);
    let hint = if files::hears_ctrl_outside() {
        "Hold Ctrl to copy"
    } else {
        "To copy, hold Ctrl before you leave Drive"
    };
    let given = places.clone();
    let Some(over) = files::drag(files::Dragged {
        places,
        moves: format!("Move {what}\n{hint}"),
        copies: format!("Copy {what}"),
    }) else {
        return;
    };
    // The window drags it now, and not the page.
    event.prevent_default();
    dioxus::core::spawn_forever(async move {
        if over.await == Ok(true) {
            drive.handed.keep(&given);
        }
        // The page hears of a drop in itself only after that.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        shared.dragging.set(Vec::new());
        document::eval("window.driveHeld = null;");
    });
}

/// Something is let go over a folder of the page.
pub(super) fn dropped_on(mut shared: Shared, event: &DragEvent, to: Target) {
    let items = std::mem::take(&mut *shared.dragging.write());
    event.stop_propagation();
    if items.is_empty() {
        dropped(shared, event, Some(to));
        return;
    }
    event.prevent_default();
    shared.ticked.set(Vec::new());
    let_go(event, move |copies| send(shared, items, to, !copies));
}

/// Does something with what is let go, once it is known whether the user wants
/// copies.
fn let_go(event: &DragEvent, then: impl FnOnce(bool) + 'static) {
    let held = event.modifiers();
    let copies = held.ctrl() || held.meta();
    dioxus::core::spawn_forever(async move {
        then(copies || files::wants_copy().await);
    });
}

/// Tells the page whether Ctrl is held, for as long as something is dragged
/// over a window.
pub(super) fn tell_of_ctrl(mut is_told: Signal<bool>) {
    if *is_told.peek() {
        return;
    }
    is_told.set(true);
    dioxus::core::spawn_forever(async move {
        loop {
            let held = files::is_ctrl_held();
            let goes_on = document::eval(&format!("return window.driveCtrl({held});"));
            if !matches!(goes_on.await, Ok(serde_json::Value::Bool(true))) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        is_told.set(false);
    });
}

/// Something is let go in the window, over a folder or not.
pub(super) fn dropped(mut shared: Shared, event: &DragEvent, into: Option<Target>) {
    event.prevent_default();
    if !std::mem::take(&mut *shared.dragging.write()).is_empty() {
        return;
    }
    let places = upload::paths(&event.files());
    let_go(event, move |copies| {
        upload::dropped(shared, places, into, !copies);
    });
}

/// What a shortcut is for: everything that is selected, else the item that has
/// the focus.
fn chosen(shared: Shared, focused: Option<&str>) -> Vec<Here> {
    let ticked = shared.ticked.peek().clone();
    if !ticked.is_empty() {
        return ticked;
    }
    let shown = shared.shown.peek();
    let focused = shown.iter().find(|here| Some(&*here.key()) == focused);
    focused.cloned().into_iter().collect()
}

fn hold(mut shared: Shared, items: Vec<Here>, moves: bool) {
    let be = match (items.len(), moves) {
        (1, true) => "is cut",
        (1, false) => "is copied",
        (_, true) => "are cut",
        (_, false) => "are copied",
    };
    let wherever = "Open a folder here or in a file explorer and press Ctrl+V.";
    let text = format!("{} {be}. {wherever}", names(&items));
    let clip = Clip { items, moves };
    shared.clip.set(Some(clip.clone()));
    shared.hush();
    shared.say(text);
    let drive = shared.hub.peek().clone();
    let Some(drive) = drive.filter(|_| is_in_window()) else {
        return;
    };
    match hand_out(&drive, &clip.items, moves) {
        Ok(places) => {
            let Some(lost) = files::keep(files::InClipboard { places, cut: moves }) else {
                return;
            };
            dioxus::core::spawn_forever(async move {
                if lost.await.is_ok() && *shared.clip.peek() == Some(clip) {
                    shared.clip.set(None);
                }
            });
        }
        Err(problem) => shared.problem.set(Some(problem.to_string())),
    }
}

fn paste(mut shared: Shared) {
    let page = shared.page.peek().clone();
    if matches!(page, Page::Folder(..)) && shared.folder.peek().is_none() {
        // The user was faster than the folder.
        dioxus::core::spawn_forever(async move {
            for _ in 0..100 {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                if *shared.page.peek() != page {
                    return;
                }
                if shared.folder.peek().is_some() {
                    paste(shared);
                    return;
                }
            }
        });
        return;
    }
    let to = Target::open(shared);
    let clip = shared.clip.peek().clone();
    if let Some(Clip { items, moves }) = clip {
        if moves {
            shared.clip.set(None);
            files::empty();
        }
        shared.ticked.set(Vec::new());
        match to {
            Some(to) => send(shared, items, to, moves),
            None => shared.ask(Question::Send(items, moves)),
        }
        return;
    }
    dioxus::core::spawn_forever(async move {
        let Some(files::InClipboard { places, cut }) = files::kept().await else {
            shared.say("Nothing is cut or copied yet.");
            return;
        };
        if cut {
            files::empty();
        }
        upload::dropped(shared, places, None, cut);
    });
}

/// Undoes what the notice offers to undo.
fn undo(shared: Shared) {
    let offer = shared.offered.peek().1.clone();
    match offer {
        Some((_, Offer::PutBack(items))) => {
            shared.withdraw();
            menu::restore(shared, &items);
        }
        Some((_, Offer::MoveBack(items))) => {
            shared.withdraw();
            move_back(shared, &items);
        }
        Some((_, Offer::Stop(..))) | None => {}
    }
}

fn shortcut(mut shared: Shared, name: &str, focused: Option<&str>) {
    let in_trash = *shared.page.peek() == Page::Trash;
    match name {
        "all" => {
            let all = shared.shown.peek().clone();
            shared.ticked.set(all);
        }
        "paste" => paste(shared),
        "undo" => undo(shared),
        "escape" => {
            if shared.clip.peek().as_ref().is_some_and(|clip| clip.moves) {
                shared.clip.set(None);
                shared.hush();
                files::empty();
            }
        }
        _ if in_trash => {}
        _ => {
            let items = chosen(shared, focused);
            match (name, items.as_slice()) {
                (_, []) => shared.say("Select something first."),
                ("cut", _) => hold(shared, items, true),
                ("copy", _) => hold(shared, items, false),
                ("delete", _) if items.iter().all(may_go) => menu::trash(shared, &items),
                ("rename", [one]) if may_go(one) => {
                    shared.ask(Question::Rename(one.clone()));
                }
                _ => {}
            }
        }
    }
}

/// Listens for the shortcuts, for files that are dropped in a file explorer, and
/// for items that other programs moved away.
#[component]
pub(super) fn Hands() -> Element {
    let shared = Shared::use_it();
    use_future(move || async move {
        let mut pressed = document::eval(SHORTCUTS);
        while let Ok((name, focused)) = pressed.recv::<(String, Option<String>)>().await {
            shortcut(shared, &name, focused.as_deref());
        }
    });
    use_future(move || async move {
        files::drops(|files::Drop { folder, copies }| {
            let items = shared.dragged.peek().clone();
            take_out(shared, &items, &folder, !copies);
        })
        .await;
    });
    let drive = shared.hub;
    use_resource(move || {
        let drive = drive.read().clone();
        async move {
            let Some(drive) = drive else {
                return;
            };
            let mut moved = drive.handed.watch();
            while let Ok(moved) = moved.recv().await {
                follow(shared, moved);
            }
        }
    });
    rsx! {}
}

fn follow(mut shared: Shared, moved: crate::handed::Moved) {
    match moved.result {
        Ok(()) => shared.say(format!(
            "{} is moved to this computer. The original is in the trash.",
            moved.name
        )),
        Err(problem) => shared.problem.set(Some(format!(
            "{} is on this computer, but the original could not be put in the trash: {problem}",
            moved.name
        ))),
    }
    if shared.clip.peek().as_ref().is_some_and(|clip| clip.moves) {
        shared.clip.set(None);
    }
    shared.refresh();
}

/// Tells which shortcut is pressed, and the item that has the focus. Fields keep
/// their own, and so does a question.
const SHORTCUTS: &str = "
    const withCtrl = { x: 'cut', c: 'copy', v: 'paste', a: 'all', z: 'undo' };
    const alone = { Delete: 'delete', F2: 'rename', Escape: 'escape' };
    window.addEventListener('keydown', (event) => {
        if (event.altKey || event.shiftKey || event.repeat
            || document.querySelector('.dialog, .menu.at')
            || event.target.closest?.('input:not([type=checkbox]), textarea, select')) { return; }
        const held = event.ctrlKey || event.metaKey;
        const name = held ? withCtrl[event.key.toLowerCase()] : alone[event.key];
        if (!name || (name === 'copy' && !getSelection().isCollapsed)) { return; }
        if (name !== 'escape') { event.preventDefault(); }
        const focused = document.activeElement?.closest('[data-key]')?.dataset.key ?? null;
        dioxus.send([name, focused]);
    });
    await new Promise(() => {});";

/// Selects with Ctrl or Shift. False if neither is held.
pub(super) fn select(mut shared: Shared, held: Modifiers, here: &Here) -> bool {
    if held.shift() {
        let shown = shared.shown.peek();
        let at = |key: &str| shown.iter().position(|one| one.key() == key);
        let to = at(&here.key());
        let from = shared.anchor.peek().as_deref().and_then(at).or(to);
        if let (Some(from), Some(to)) = (from, to) {
            let range = shown[from.min(to)..=from.max(to)].to_vec();
            drop(shown);
            let mut ticked = shared.ticked.write();
            for one in range {
                if !ticked.iter().any(|there| there.key() == one.key()) {
                    ticked.push(one);
                }
            }
        }
        true
    } else if held.ctrl() || held.meta() {
        super::rows::toggle(shared, here);
        true
    } else {
        false
    }
}

/// The order of the page, if the user chose none.
pub(super) fn order(shared: Shared, page: &Page) -> Option<Order> {
    (shared.order)().or(match page {
        Page::Recent | Page::Trash | Page::Search(_) => None,
        _ => Some(Order::Name),
    })
}
