//! Events in a list: what a search found, and invitations to answer.

use app_ui::parts::{Button, Card, Look, Weight};
use calendar_data::Tz;
use dioxus::prelude::*;

use super::answers::Answers;
use super::detail::Detail;
use super::load::use_loaded;
use super::{Failed, Shared};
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
                div { class: "bar", h2 { "{title}" } }
                match &*loaded {
                    None => rsx! {
                        p { class: "loading", role: "status", "Loading…" }
                    },
                    Some(Err(problem)) => rsx! {
                        div { class: "page", role: "alert",
                            Card { title: "Can't show this", weight: Weight::Danger, p { "{problem}" } }
                        }
                    },
                    Some(Ok(found)) => rsx! {
                        Failed { failed: found.failed.clone() }
                        if found.found.is_empty() && found.failed.is_empty() {
                            div { class: "page", p { "{empty}" } }
                        }
                        ul { "aria-label": "{title}",
                            for shown in found.found.clone() {
                                li { key: "{written(&shown)}",
                                    button {
                                        class: "row",
                                        r#type: "button",
                                        "aria-current": if picked.as_ref() == Some(&shown) { "true" },
                                        onclick: {
                                            let shown = shown.clone();
                                            move |_| shared.picked.set(Some(shown.clone()))
                                        },
                                        strong { "{words::title(&shown.entry.event)}" }
                                        span { class: "quiet", "{words::when(&shown.entry.event, zone)}" }
                                        span { class: "quiet", "{words::calendar_in(&shown.calendar, &shown.account)}" }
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
        div { class: "bar", h2 { "Invitations" } }
        match &*loaded {
            None => rsx! {
                p { class: "loading", role: "status", "Loading…" }
            },
            Some(Err(problem)) => rsx! {
                div { class: "page", role: "alert",
                    Card { title: "Can't show this", weight: Weight::Danger, p { "{problem}" } }
                }
            },
            Some(Ok(found)) => rsx! {
                Failed { failed: found.failed.clone() }
                div { class: "page",
                    if found.found.is_empty() && found.failed.is_empty() {
                        p { "No invitation waits for your answer." }
                    }
                    for shown in found.found.clone() {
                        Invitation { key: "{written(&shown)}", shown, zone }
                    }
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
        section { class: "card invitation",
            div {
                h3 { "{title}" }
                p { "{words::when(event, zone)}" }
                p { class: "quiet", "From {from}, to {words::calendar_in(&shown.calendar, &shown.account)}" }
            }
            Answers { shown: shown.clone() }
            div { class: "buttons",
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
