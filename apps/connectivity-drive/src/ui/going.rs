//! How the transfers go: what the user is told of them, and what it takes to go
//! on.

use std::time::Duration;

use dioxus::prelude::*;

use super::{Question, Shared, hands};
use crate::{Backend, Drive, Job, Problem, Status, Transfer};

/// Keeps the transfers current, and brings up what needs the user.
pub(super) async fn follow_transfers(backend: Backend, mut shared: Shared) {
    let drive = loop {
        match backend.hub().await {
            Ok(drive) => break drive,
            Err(_) => tokio::time::sleep(Duration::from_secs(3)).await,
        }
    };
    let mut changed = drive.transfers.watch();
    let mut before = drive.transfers.list();
    loop {
        let now = drive.transfers.list();
        let was = |id: u64| before.iter().find(|one| one.id == id);
        for transfer in now.iter().filter(|one| one.status.is_over()) {
            // Those of a batch are told of together.
            let alone = !shared.places.peek().contains_key(&transfer.batch);
            if alone && was(transfer.id).is_none_or(|was| !was.status.is_over()) {
                ended(shared, transfer);
            }
        }
        for transfer in before.iter().filter(|one| one.status == Status::Open) {
            if !now.iter().any(|one| one.id == transfer.id) {
                closed(shared, &drive, transfer);
            }
        }
        before.clone_from(&now);
        shared.transfers.set(now);
        if changed.changed().await.is_err() {
            return;
        }
        // Every byte counts as a change; a few times a second is enough.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn ended(mut shared: Shared, transfer: &Transfer) {
    match &transfer.status {
        Status::Failed(Problem::NameTaken { .. }) if shared.question.peek().is_none() => {
            shared.ask(Question::Taken(transfer.id));
        }
        Status::Failed(problem) => {
            let text = format!("{}: {problem}", transfer.name);
            shared.problem.set(Some(text));
        }
        // A download changes nothing at the service.
        Status::Done if !matches!(transfer.job, Job::Download { .. }) => {
            shared.say(format!("{} is done.", transfer.name));
            shared.refresh();
        }
        _ => {}
    }
}

/// Asks what a batch needs to know, and tells when all of it is over.
pub(super) fn follow_batches(mut shared: Shared) {
    let transfers = shared.transfers.read().clone();
    let is_free = shared.question.read().is_none();
    let places = shared.places.peek().clone();
    for (batch, place) in places {
        let those = || transfers.iter().filter(move |one| one.batch == batch);
        if those().next().is_none() {
            continue;
        }
        if let Some(taken) = those().find(|one| one.is_taken()) {
            if is_free {
                shared.ask(Question::Taken(taken.id));
                return;
            }
        } else if those().all(|one| one.status.is_over()) {
            shared.places.write().remove(&batch);
            shared.refresh();
            over(shared, &those().collect::<Vec<_>>(), &place);
        }
    }
}

fn over(mut shared: Shared, batch: &[&Transfer], place: &str) {
    let failed: Vec<String> = batch
        .iter()
        .filter_map(|one| match &one.status {
            Status::Failed(problem) => Some(format!("{}: {problem}", one.name)),
            _ => None,
        })
        .collect();
    if let Some(first) = failed.first() {
        let more = match failed.len() - 1 {
            0 => String::new(),
            more => format!(" And {more} more, see Transfers."),
        };
        shared.problem.set(Some(format!("{first}{more}")));
    }
    if batch.iter().any(|one| one.status == Status::Cancelled) {
        shared.say("Stopped. What had already arrived is kept.");
        return;
    }
    let done = batch.iter().filter(|one| one.status == Status::Done);
    let (left, done): (Vec<&&Transfer>, Vec<&&Transfer>) = done.partition(|one| one.left_out);
    let of = |those: &[&&Transfer]| {
        let what = hands::called(those.iter().map(|one| &*one.name));
        format!("{what} {}", if those.len() == 1 { "is" } else { "are" })
    };
    let mut said = Vec::new();
    if !done.is_empty() {
        let moved = if done.iter().all(|one| one.job.moves()) {
            "moved"
        } else {
            "copied"
        };
        said.push(format!("{} {moved} to {place}.", of(&done)));
    }
    if !left.is_empty() {
        said.push(format!("{} left out.", of(&left)));
    }
    said.extend(batch.iter().filter_map(|one| one.note.clone()));
    if !said.is_empty() {
        shared.say(said.join(" "));
    }
}

/// Tells once, and never again, what happens to a file that was closed.
fn closed(shared: Shared, drive: &Drive, transfer: &Transfer) {
    let told = drive.hub.folder().join("told-of-closing");
    if std::fs::File::create_new(told).is_ok() {
        shared.say(format!(
            "{} is closed, and its copy is deleted from this computer.",
            transfer.name
        ));
    }
}
