//! Events in a list: what a search found, and invitations to answer.

use accounts_client::AccountInfo;
use app_ui::parts::{Button, Look};
use calendar_data::Tz;
use dioxus::prelude::*;

use super::answers::Answers;
use super::detail::Detail;
use super::load::use_loaded;
use super::stand_ins::{AccountTag, Notice, Row, TitleBar, letters};
use super::{Failed, Shared, Swatch};
use crate::{Problem, Shown, Together, words, written};

/// What a list shows, or that it is still read.
#[component]
fn List(
    title: String,
    loaded: Resource<Result<Together<Shown>, Problem>>,
    empty: String,
) -> Element {
    let mut shared = Shared::use_it();
    let zone = shared.zone();
    let picked = (shared.picked)();
    let loaded = loaded.read();
    rsx! {
        div { class: if picked.is_some() { "calendars picked" } else { "calendars" },
            div { class: "shown",
                TitleBar { title: title.clone() }
                match &*loaded {
                    None => rsx! {
                        p { class: "loading", role: "status", "Loading…" }
                    },
                    Some(Err(problem)) => rsx! {
                        Notice { title: "Can't show this", danger: true, p { "{problem}" } }
                    },
                    Some(Ok(found)) => rsx! {
                        Failed { failed: found.failed.clone() }
                        if found.found.is_empty() && found.failed.is_empty() {
                            p { class: "loading", "{empty}" }
                        }
                        ul { class: "found", "aria-label": "{title}",
                            for shown in found.found.clone() {
                                li { key: "{written(&shown)}",
                                    Row {
                                        name: words::title(&shown.entry.event),
                                        about: words::when(&shown.entry.event, zone),
                                        mark: rsx! { Swatch { color: color_of(&shown) } },
                                        end: rsx! {
                                            span { class: "in-calendar", "{shown.calendar.name}" }
                                            InAccount { account: shown.account.clone() }
                                        },
                                        current: picked.as_ref() == Some(&shown),
                                        onclick: move |()| shared.picked.set(Some(shown.clone())),
                                    }
                                }
                            }
                        }
                    },
                }
            }
            if let Some(shown) = picked.clone() {
                Detail { shown }
            }
        }
    }
}

fn color_of(shown: &Shown) -> String {
    let own = shown.entry.event.color.as_ref();
    own.unwrap_or(&shown.calendar.color).clone()
}

/// The account something is in.
#[component]
fn InAccount(account: AccountInfo) -> Element {
    let accounts = Shared::use_it().accounts;
    let accounts = accounts.read();
    let names: Vec<&str> = accounts.iter().map(|one| &*one.name).collect();
    let at = accounts.iter().position(|one| one.id == account.id);
    let mine = at.and_then(|at| letters(&names).into_iter().nth(at));
    rsx! {
        AccountTag { letters: mine.unwrap_or_default(), name: account.name.clone() }
    }
}

#[component]
pub(super) fn Results(text: ReadSignal<String>) -> Element {
    let shared = Shared::use_it();
    let loaded = use_loaded(move |hub| {
        let (text, today, zone) = (text(), shared.today(), shared.zone());
        async move {
            // The next letter may follow.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            hub.search(&text, today, zone).await
        }
    });
    rsx! {
        List { title: "Search: {text}", loaded, empty: "No event has these words." }
    }
}

#[component]
pub(super) fn Invitations() -> Element {
    let shared = Shared::use_it();
    let loaded = use_loaded(move |hub| {
        let (today, zone) = (shared.today(), shared.zone());
        async move { hub.invitations(today, zone).await }
    });
    let zone = shared.zone();
    let loaded = loaded.read();
    rsx! {
        TitleBar { title: "Invitations" }
        match &*loaded {
            None => rsx! {
                p { class: "loading", role: "status", "Loading…" }
            },
            Some(Err(problem)) => rsx! {
                Notice { title: "Can't show this", danger: true, p { "{problem}" } }
            },
            Some(Ok(found)) => rsx! {
                Failed { failed: found.failed.clone() }
                if found.found.is_empty() && found.failed.is_empty() {
                    p { class: "loading", "No invitation waits for your answer." }
                }
                for shown in found.found.clone() {
                    Invitation { key: "{written(&shown)}", shown, zone }
                }
            },
        }
    }
}

/// An invitation that waits for an answer.
#[component]
fn Invitation(shown: Shown, zone: Tz) -> Element {
    let mut shared = Shared::use_it();
    let event = &shown.entry.event;
    let from = event.organizer.as_ref().map(|one| one.email.clone());
    let from = from.unwrap_or_default();
    let title = words::title(event).to_owned();
    let day = event.start.seen_in(zone).date();
    rsx! {
        section { class: "invitation", "aria-label": "{title}",
            div {
                h3 { "{title}" }
                p { "{words::when(event, zone)}" }
                p { class: "quiet", "From {from}, to {words::calendar_in(&shown.calendar, &shown.account)}" }
            }
            div { class: "buttons",
                Answers { shown: shown.clone() }
                Button {
                    label: "Show in calendar",
                    about: title.clone(),
                    look: Look::Bare,
                    onclick: move |()| {
                        let view = *shared.view.peek();
                        shared.show_day(day, view);
                        shared.picked.set(Some(shown.clone()));
                    },
                }
            }
        }
    }
}
