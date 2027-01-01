//! What a page is made of: its title, its sections, and their rows. Lines
//! divide them, never boxes.

use dioxus::prelude::*;

use super::{Icon, Picture};

/// The line with a page's title, which stays in sight.
#[component]
pub fn TitleBar(
    /// The title.
    title: String,
    /// It changes while the user stays on the page, so screen readers say it.
    #[props(default)]
    live: bool,
    /// What can be done with the page, at the right.
    #[props(default)]
    children: Element,
) -> Element {
    rsx! {
        div { class: "title",
            h2 { "aria-live": if live { "polite" }, "{title}" }
            {children}
        }
    }
}

/// A part of a page under a small heading, such as settings as
/// [`Line`](super::Line)s.
#[component]
pub fn Section(
    /// The heading.
    title: String,
    /// What is in it.
    children: Element,
) -> Element {
    rsx! {
        section { class: "section", "aria-label": "{title}",
            h3 { "{title}" }
            {children}
        }
    }
}

/// Something the user should see before the rest of the page, with what they
/// can do about it.
#[component]
pub fn Notice(
    /// What it is.
    title: String,
    /// Something went wrong. Screen readers say it at once.
    #[props(default)]
    danger: bool,
    /// More about it, and its buttons.
    children: Element,
) -> Element {
    rsx! {
        section {
            class: if danger { "notice danger" } else { "notice" },
            role: if danger { "alert" },
            "aria-label": "{title}",
            h3 { "{title}" }
            {children}
        }
    }
}

/// A few choices beside each other, of which one holds: how a page is shown.
#[component]
pub fn Views(
    /// What they choose, for screen readers.
    label: String,
    /// The choices, as (value, words).
    options: Vec<(String, String)>,
    /// The value chosen now.
    chosen: String,
    /// Called with the value the user picks.
    onchange: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "views", role: "group", "aria-label": "{label}",
            for (value , words) in options {
                button {
                    key: "{value}",
                    class: "button",
                    r#type: "button",
                    "aria-pressed": if value == chosen { "true" } else { "false" },
                    onclick: move |_| onchange.call(value.clone()),
                    "{words}"
                }
            }
        }
    }
}

/// A thing in a list, which opens when its name is pressed.
#[component]
pub fn Row(
    /// Its name.
    name: String,
    /// More about it, after the name or under it.
    #[props(default)]
    about: Option<String>,
    /// A picture or [`Mark`](super::Mark) before it.
    #[props(default)]
    mark: Option<Element>,
    /// What is at its right, such as a [`StatusMark`](super::StatusMark), an
    /// [`AccountTag`](super::AccountTag) or a button.
    #[props(default)]
    end: Option<Element>,
    /// It is the one shown beside the list.
    #[props(default)]
    current: bool,
    /// Called when it's opened.
    onclick: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "item",
            {mark}
            button {
                class: "name",
                r#type: "button",
                "aria-current": if current { "true" },
                onclick: move |_| onclick.call(()),
                span { "{name}" }
                if let Some(about) = about {
                    small { "{about}" }
                }
            }
            {end}
        }
    }
}

/// A thing in a list whose settings unfold under it.
#[component]
pub fn Folding(
    /// Its name.
    name: String,
    /// More about it, after the name or under it.
    #[props(default)]
    about: Option<String>,
    /// A picture or [`Mark`](super::Mark) before it.
    #[props(default)]
    mark: Option<Element>,
    /// Whether it is unfolded.
    open: bool,
    /// Called when the user folds or unfolds it.
    ontoggle: EventHandler<()>,
    /// What unfolds, such as [`Line`](super::Line)s.
    children: Element,
) -> Element {
    rsx! {
        button {
            class: "item folding",
            r#type: "button",
            "aria-expanded": if open { "true" } else { "false" },
            onclick: move |_| ontoggle.call(()),
            {mark}
            span { class: "name",
                span { "{name}" }
                if let Some(about) = about {
                    small { "{about}" }
                }
            }
            Picture { icon: if open { Icon::More } else { Icon::Next } }
        }
        if open {
            div { class: "unfolded", role: "group", "aria-label": "{name}", {children} }
        }
    }
}
