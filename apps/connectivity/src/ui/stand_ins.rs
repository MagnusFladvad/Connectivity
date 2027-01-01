//! Parts of the shared design that `app-ui` doesn't have yet, under the names
//! that they get there. This file goes away when it has them.

use app_ui::parts::{Icon, Picture};
use dioxus::prelude::*;

/// The line above a page: its title, and what can be done with all of it.
#[component]
pub(super) fn TitleBar(title: String, #[props(default)] children: Element) -> Element {
    rsx! {
        div { class: "title-bar",
            h2 { "{title}" }
            {children}
        }
    }
}

/// A part of a page under a small heading.
#[component]
pub(super) fn Section(title: String, children: Element) -> Element {
    rsx! {
        section { class: "section", "aria-label": "{title}",
            h3 { "{title}" }
            {children}
        }
    }
}

/// Something the user should know before the rest of the page.
#[component]
pub(super) fn Notice(title: String, #[props(default)] danger: bool, children: Element) -> Element {
    rsx! {
        section {
            class: if danger { "notice danger" } else { "notice" },
            role: if danger { "alert" },
            h3 { "{title}" }
            {children}
        }
    }
}

/// An account's letter.
#[component]
pub(super) fn Mark(letters: String) -> Element {
    rsx! {
        span { class: "mark", "aria-hidden": "true", "{letters}" }
    }
}

/// How something stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Here,
    Waiting,
    Paused,
    Failed,
}

/// A status: its picture and its word.
#[component]
pub(super) fn StatusMark(status: Status, word: String) -> Element {
    let (icon, class) = match status {
        Status::Here => (Icon::Check, "status"),
        Status::Waiting => (Icon::Clock, "status"),
        Status::Paused => (Icon::Pause, "status"),
        Status::Failed => (Icon::Warning, "status failed"),
    };
    rsx! {
        span { class,
            Picture { icon }
            span { "{word}" }
        }
    }
}

/// The letters of all accounts, in their order.
pub(super) fn letters(names: &[&str]) -> Vec<String> {
    let first = |name: &str| {
        let letter = name.chars().find(|letter| letter.is_alphanumeric());
        letter.map_or_else(|| "?".to_owned(), |one| one.to_uppercase().collect())
    };
    let all: Vec<String> = names.iter().map(|name| first(name)).collect();
    let numbered = all.iter().enumerate().map(|(at, letter)| {
        match all[..at].iter().filter(|one| *one == letter).count() {
            0 => letter.clone(),
            before => format!("{letter}{}", before + 1),
        }
    });
    numbered.collect()
}
