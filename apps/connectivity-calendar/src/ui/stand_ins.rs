//! Parts of the shared design that `app-ui` doesn't have yet, under the names
//! that they get there. This file goes away when it has them.

use dioxus::prelude::*;

/// The line above a page: its title, and what can be done with all of it.
#[component]
pub(super) fn TitleBar(
    title: String,
    /// Its title changes while the user is on the page, and is then read out.
    #[props(default)]
    live: bool,
    #[props(default)] children: Element,
) -> Element {
    rsx! {
        div { class: "title-bar",
            h2 { "aria-live": if live { "polite" }, "{title}" }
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

/// An account, by its letter and its name.
#[component]
pub(super) fn AccountTag(letters: String, name: String) -> Element {
    rsx! {
        span { class: "account-tag", title: "{name}",
            span { class: "mark", "aria-hidden": "true", "{letters}" }
            span { class: "name", "{name}" }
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

/// A few choices beside each other, one of which is pressed.
#[component]
pub(super) fn Views(
    label: String,
    options: Vec<(String, String)>,
    chosen: String,
    onchange: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "views", role: "group", "aria-label": "{label}",
            for (value , words) in options {
                button {
                    key: "{value}",
                    r#type: "button",
                    "aria-pressed": if chosen == value { "true" } else { "false" },
                    onclick: move |_| onchange.call(value.clone()),
                    "{words}"
                }
            }
        }
    }
}

/// An entry of a list that opens something.
#[component]
pub(super) fn Row(
    name: String,
    #[props(default)] about: Option<String>,
    #[props(default)] mark: Option<Element>,
    #[props(default)] end: Option<Element>,
    #[props(default)] current: bool,
    onclick: EventHandler<()>,
) -> Element {
    rsx! {
        button {
            class: "list-row",
            r#type: "button",
            "aria-current": if current { "true" },
            onclick: move |_| onclick.call(()),
            {mark}
            span { class: "name",
                "{name}"
                if let Some(about) = about {
                    small { "{about}" }
                }
            }
            {end}
        }
    }
}
