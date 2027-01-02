//! What is copied and moved now, and what was.

use accounts_client::AccountId;
use app_ui::parts::{Button, Icon, Look, Progress, Status as StatusOf, StatusMark, TitleBar};
use dioxus::prelude::*;

use super::Shared;
use crate::{IfTaken, Job, Status, Transfer, Transfers};

/// How it goes, as a mark and in words.
fn state(transfer: &Transfer) -> Element {
    let percent = transfer.percent();
    let (status, words) = match &transfer.status {
        Status::Waiting => (StatusOf::Waiting, "Waiting".to_owned()),
        Status::Running => {
            let doing = match &transfer.job {
                Job::Open { .. } | Job::Keep { .. } => "Downloading",
                job if job.moves() => "Moving",
                _ => "Copying",
            };
            (StatusOf::Going(percent), format!("{doing} {percent}%"))
        }
        Status::Paused => (StatusOf::Paused, format!("Paused at {percent} percent")),
        Status::Done => (StatusOf::Here, "Done".to_owned()),
        Status::Open => (StatusOf::Here, StatusOf::Here.words()),
        Status::Failed(_) => (StatusOf::Failed, "Failed".to_owned()),
        Status::Cancelled => return rsx! { span { class: "quiet", "Cancelled" } },
    };
    rsx! { StatusMark { status, words } }
}

#[component]
pub(super) fn TransfersPage() -> Element {
    let shared = Shared::use_it();
    let mut transfers = shared.transfers.read().clone();
    // Nothing moves any more once a file is open.
    transfers.retain(|transfer| transfer.status != Status::Open);
    let running = transfers.iter().filter(|t| !t.status.is_over()).count();
    let is_over = transfers
        .iter()
        .any(|t| matches!(t.status, Status::Done | Status::Cancelled));
    rsx! {
        div {
            TitleBar { title: "Transfers",
                if running > 1 {
                    Button {
                        label: "Stop all",
                        onclick: move |()| {
                            if let Some(drive) = shared.hub.peek().as_ref() {
                                for transfer in drive.transfers.list() {
                                    drive.transfers.cancel(transfer.id);
                                }
                            }
                        },
                    }
                }
                if is_over {
                    Button {
                        label: "Clear finished",
                        onclick: move |()| {
                            if let Some(drive) = shared.hub.peek().as_ref() {
                                drive.transfers.clear();
                            }
                        },
                    }
                }
            }
            if transfers.is_empty() {
                p { class: "page quiet", "What is on its way appears here." }
            }
            for transfer in transfers.into_iter().rev() {
                OneTransfer { key: "{transfer.id}", id: transfer.id }
            }
        }
    }
}

#[component]
fn OneTransfer(id: u64) -> Element {
    let shared = Shared::use_it();
    let Some(transfer) = shared.transfers.read().iter().find(|t| t.id == id).cloned() else {
        return rsx! {};
    };
    let account = |id: &AccountId| shared.account(id).map_or_else(String::new, |a| a.title());
    let verb = if transfer.job.moves() { "Move" } else { "Copy" };
    let what = match &transfer.job {
        Job::Upload { account: to, .. } | Job::Copy { to, .. } => {
            format!("{verb} to {}", account(to))
        }
        Job::Download { to, .. } => {
            let folder = to.file_name().unwrap_or(to.as_os_str());
            format!("{verb} to {} on this computer", folder.to_string_lossy())
        }
        Job::Keep { account: from, .. } => format!(
            "Download from {}. It stays on this computer.",
            account(from)
        ),
        Job::Open { account: from, .. } => {
            format!(
                "Download from {}. It opens when it is ready.",
                account(from)
            )
        }
    };
    let opens = matches!(transfer.job, Job::Open { .. });
    let over = transfer.status.is_over();
    let paused = transfer.status == Status::Paused;
    let taken = transfer.is_taken();
    let is_here = matches!(transfer.job, Job::Download { .. });
    let again = matches!(transfer.status, Status::Failed(_) | Status::Cancelled);
    let act = move |action: fn(&Transfers, u64)| {
        move |()| {
            if let Some(drive) = shared.hub.peek().as_ref() {
                action(&drive.transfers, id);
            }
        }
    };
    rsx! {
        section { class: "transfer", "aria-label": "{transfer.name}",
            div {
                h3 { "{transfer.name}" }
                p { class: "quiet", "{what}" }
            }
            {state(&transfer)}
            if !over {
                Progress { label: "Progress of {transfer.name}", done: transfer.done, all: transfer.total }
            }
            if let Status::Failed(problem) = &transfer.status {
                p { class: "why", role: "alert", "{problem}" }
            }
            if let Some(note) = &transfer.note {
                p { class: "quiet", "{note}" }
            }
            if !over || taken || again {
                div { class: "buttons",
                    if !over && opens {
                        Button { label: "Stop", about: "downloading {transfer.name}", onclick: act(Transfers::cancel) }
                    } else if !over {
                        Button {
                            label: if paused { "Go on" } else { "Pause" },
                            about: "{transfer.name}",
                            icon: if paused { Icon::Play } else { Icon::Pause },
                            onclick: act(if paused { |t, id| t.pause(id, false) } else { |t, id| t.pause(id, true) }),
                        }
                        Button { label: "Cancel", about: "{transfer.name}", look: Look::Danger, onclick: act(Transfers::cancel) }
                    }
                    if taken {
                        Button { label: "Keep both", about: "{transfer.name}", onclick: act(|t, id| t.try_again(id, Some(IfTaken::KeepBoth))) }
                        Button { label: if is_here { "Replace" } else { "New version" }, about: "{transfer.name}", onclick: act(|t, id| t.try_again(id, Some(IfTaken::Replace))) }
                        Button { label: "Skip", about: "{transfer.name}", onclick: act(|t, id| t.try_again(id, Some(IfTaken::Skip))) }
                    } else if again {
                        Button { label: "Try again", about: "{transfer.name}", icon: Icon::Refresh, onclick: act(|t, id| t.try_again(id, None)) }
                    }
                }
            }
        }
    }
}
