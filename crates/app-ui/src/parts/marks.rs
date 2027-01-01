//! The marks that mean the same in every app: whose something is, and how it
//! is with it.

use dioxus::prelude::*;

use super::{Icon, Picture};

/// The letters for accounts with these names, in their order: the first letter
/// of the name, and a number from the second one that has the same.
#[must_use]
pub fn letters(names: &[&str]) -> Vec<String> {
    let first = |name: &str| {
        let letter = name.chars().find(|one| one.is_alphanumeric());
        letter.map_or_else(|| "?".to_owned(), |one| one.to_uppercase().to_string())
    };
    let firsts: Vec<String> = names.iter().map(|name| first(name)).collect();
    firsts
        .iter()
        .enumerate()
        .map(|(at, letter)| {
            let before = firsts.iter().take(at).filter(|one| *one == letter).count();
            match before {
                0 => letter.clone(),
                before => format!("{letter}{}", before + 1),
            }
        })
        .collect()
}

/// An account's letter, beside its name: screen readers get only the name.
#[component]
pub fn Mark(
    /// From [`letters`].
    letters: String,
) -> Element {
    rsx! {
        span { class: "mark", "aria-hidden": "true", "{letters}" }
    }
}

/// Whose something is, where several accounts are listed together.
#[component]
pub fn AccountTag(
    /// From [`letters`].
    letters: String,
    /// The account's name.
    name: String,
) -> Element {
    rsx! {
        span { class: "tag", title: "{name}",
            Mark { letters }
            span { "{name}" }
        }
    }
}

/// How it is with something that is fetched or sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Only at the service.
    Online,
    /// It starts when there is room for it.
    Waiting,
    /// On its way, with the percentage that is done.
    Going(u8),
    /// On this computer.
    Here,
    /// The user, or a limit, stopped it for now.
    Paused,
    /// It did not work.
    Failed,
}

impl Status {
    /// Its words, the same in every app.
    #[must_use]
    pub fn words(self) -> String {
        match self {
            Self::Online => "Online only".to_owned(),
            Self::Waiting => "Waiting".to_owned(),
            Self::Going(done) => format!("On its way {done}%"),
            Self::Here => "On this computer".to_owned(),
            Self::Paused => "Paused".to_owned(),
            Self::Failed => "Failed".to_owned(),
        }
    }

    fn class(self) -> &'static str {
        match self {
            Self::Online | Self::Waiting => "status quiet",
            Self::Going(_) | Self::Here | Self::Paused => "status",
            Self::Failed => "status failed",
        }
    }
}

/// A [`Status`], as a mark and its words.
#[component]
pub fn StatusMark(
    /// Which.
    status: Status,
    /// Other words than [`Status::words`], where those don't fit: an account is
    /// "Signed in", not "On this computer".
    #[props(default)]
    words: Option<String>,
) -> Element {
    let words = words.unwrap_or_else(|| status.words());
    let icon = match status {
        Status::Online => Icon::Cloud,
        Status::Waiting => Icon::Hourglass,
        Status::Here => Icon::Done,
        Status::Paused => Icon::Paused,
        Status::Failed | Status::Going(_) => Icon::Warning,
    };
    rsx! {
        span { class: status.class(),
            if let Status::Going(done) = status {
                svg {
                    class: "icon ring",
                    view_box: "0 0 24 24",
                    fill: "none",
                    stroke: "currentColor",
                    "aria-hidden": "true",
                    circle { cx: "12", cy: "12", r: "8.5" }
                    circle { cx: "12", cy: "12", r: "8.5", path_length: "100", stroke_dasharray: "{done.min(100)} 100" }
                }
            } else {
                Picture { icon }
            }
            span { "{words}" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_with_the_same_letter_get_a_number() {
        let names = ["Anna", "work", "anna", "", "Åse", "Alf"];
        assert_eq!(letters(&names), ["A", "W", "A2", "?", "Å", "A3"]);
    }
}
