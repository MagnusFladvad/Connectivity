//! Answering an invitation.

use dioxus::prelude::*;

use super::Shared;
use crate::{Answer, Shown, words};

/// Stores an answer, and shows the event with it if it is still the picked one.
fn give(shared: Shared, shown: Shown, answer: Answer) {
    let mut picked = shared.picked;
    let organizer = shown.entry.event.organizer.as_ref();
    let organizer = organizer.map_or_else(String::new, |one| one.email.clone());
    shared.act_and_say(move |hub| async move {
        let answered = hub.answer(&shown, answer).await?;
        if picked.peek().as_ref() == Some(&shown) {
            picked.set(Some(answered));
        }
        let words = words::answer(answer);
        Ok(format!("You answered {words}. {organizer} gets an email."))
    });
}

/// The user's answer to an invitation, and the buttons to give another.
#[component]
pub(super) fn Answers(shown: Shown) -> Element {
    let shared = Shared::use_it();
    let Some(now) = shown.own_answer() else {
        return rsx! {};
    };
    let title = words::title(&shown.entry.event).to_owned();
    rsx! {
        div { class: "buttons", role: "group", "aria-label": "Your answer to {title}",
            for (answer , name) in [(Answer::Yes, "Yes"), (Answer::Maybe, "Maybe"), (Answer::No, "No")] {
                button {
                    key: "{name}",
                    class: "button",
                    r#type: "button",
                    "aria-pressed": if now == answer { "true" } else { "false" },
                    // An answer that is on its way isn't given twice.
                    disabled: (shared.busy)(),
                    onclick: {
                        let shown = shown.clone();
                        move |_| {
                            if now != answer {
                                give(shared, shown.clone(), answer);
                            }
                        }
                    },
                    "{name}"
                }
            }
        }
    }
}
