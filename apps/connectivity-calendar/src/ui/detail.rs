//! Everything about the event the user picked.

use app_ui::parts::{Button, Icon, LinkButton, Look};
use dioxus::prelude::*;

use super::answers::Answers;
use super::dialogs::Question;
use super::edit::Editing;
use super::{Page, Shared, send};
use crate::{Draft, Shown, words};

/// A name and what it says. Nothing without a text.
#[component]
fn Fact(name: String, text: String) -> Element {
    if text.trim().is_empty() {
        return rsx! {};
    }
    rsx! {
        div {
            dt { "{name}" }
            dd { "{text}" }
        }
    }
}

#[component]
pub(super) fn Detail(shown: Shown) -> Element {
    let mut shared = Shared::use_it();
    let zone = shared.zone();
    let second = shared.settings.read().second_zone();
    let event = &shown.entry.event;
    let can_change = shown.can_change() && shown.entry.unreadable.is_none();
    let repeats = match (&event.repeat, event.replaces) {
        (Some(repeat), _) => words::repeats(repeat, event.start),
        (None, Some(_)) => "One of a series, changed by itself".to_owned(),
        (None, None) => "Never".to_owned(),
    };
    let alerts = match &event.alerts {
        Some(alerts) => words::alerts(alerts, event.all_day()),
        None => "As usual in this calendar".to_owned(),
    };
    let people: Vec<String> = event.people.iter().map(words::person).collect();
    let organizer = event.organizer.as_ref();
    let organizer = organizer.map(|person| person.email.clone());
    let addresses: Vec<String> = event.people.iter().map(|one| one.email.clone()).collect();
    let title = words::title(event).to_owned();
    rsx! {
        aside { class: "about", "aria-label": "Event",
            div { class: "heading",
                h2 { "{title}" }
                Button {
                    label: "Close event",
                    look: Look::Bare,
                    icon: Icon::Close,
                    icon_only: true,
                    onclick: move |()| shared.picked.set(None),
                }
            }
            if event.cancelled {
                p {
                    span { class: "badge", "Cancelled" }
                }
            }
            if let Some(why) = &shown.entry.unreadable {
                p { role: "note", class: "warning", "Some of this event can't be read: {why}" }
            }
            if let Some(why) = &shown.entry.doubt {
                p { role: "note", class: "warning", "It may not be from whom it says: {why}" }
            }
            if shown.own_answer().is_some() {
                section { class: "ask",
                    h3 { "Are you coming?" }
                    Answers { shown: shown.clone() }
                }
            }
            dl { class: "facts",
                Fact { name: "When", text: words::when(event, zone) }
                Fact { name: "There", text: words::other_zone(event, zone).unwrap_or_default() }
                Fact {
                    name: "Your second time zone",
                    text: words::second_zone(event, zone, second).unwrap_or_default(),
                }
                Fact { name: "Repeats", text: repeats }
                Fact { name: "Calendar", text: shown.calendar.name.clone() }
                Fact { name: "Account", text: "{shown.account.name}\n{words::service(&shown.account)}" }
                Fact { name: "Where", text: event.place.clone() }
                Fact { name: "Invited by", text: organizer.unwrap_or_default() }
                Fact { name: "People", text: people.join("\n") }
                Fact { name: "Alerts", text: alerts }
                Fact { name: "Note", text: event.note.clone() }
            }
            if !shown.calendar.writable {
                p { class: "quiet", "This calendar can only be read." }
            }
            div { class: "buttons",
                if let Some(call) = event.call() {
                    LinkButton { label: "Join call", look: Look::Primary, href: call }
                }
                if can_change {
                    Button {
                        label: "Edit",
                        // One button stands out, and a call is why it is opened.
                        look: if event.call().is_some() { Look::Plain } else { Look::Primary },
                        onclick: {
                            let shown = shown.clone();
                            move |()| shared.go(Page::Edit(Box::new(Editing::of(&shown, zone))))
                        },
                    }
                }
                Button {
                    label: "Duplicate",
                    onclick: {
                        let shown = shown.clone();
                        move |()| {
                            let draft = Draft::duplicate(&shown.entry.event, zone);
                            shared.duplicate(&shown, draft);
                        }
                    },
                }
                if !addresses.is_empty() {
                    LinkButton { label: "Email people", href: "mailto:{addresses.join(\",\")}" }
                    Button {
                        label: "Copy addresses",
                        onclick: {
                            let addresses = addresses.join(", ");
                            move |()| send::copy(shared, &addresses, "The addresses are copied.")
                        },
                    }
                }
                if shown.entry.unreadable.is_none() {
                    Button {
                        label: "Copy or move",
                        onclick: {
                            let shown = shown.clone();
                            move |()| shared.ask(Question::Send(shown.clone()))
                        },
                    }
                }
                if shown.can_delete() {
                    Button {
                        label: "Delete",
                        look: Look::Danger,
                        onclick: {
                            let shown = shown.clone();
                            move |()| shared.ask(Question::Delete(shown.clone()))
                        },
                    }
                }
            }
        }
    }
}
