//! The keyboard shortcuts. Each is one key, so the user can turn them off
//! (WCAG 2.1.4), and they rest while someone types or answers a question.

use dioxus::prelude::*;

use super::dialogs::Question;
use super::{Page, Shared};
use crate::View;

/// What the keys do, for the user.
pub(super) const HINT: &str = "N: new event. T: today. G: go to a date. J and K: next and previous. \
     1 to 5: day, 3 days, work week, week and month.";

/// Sends each key that is pressed outside a field.
const LISTEN: &str = r"
    addEventListener('keydown', (event) => {
        if (event.ctrlKey || event.altKey || event.metaKey || event.repeat) return;
        if (event.key.length !== 1 || event.defaultPrevented) return;
        const at = event.target;
        if (at.closest?.('input, select, textarea, [contenteditable], [role=dialog]')) return;
        dioxus.send(event.key.toLowerCase());
    });
    await new Promise(() => {});
";

/// Does what the pressed keys say, for as long as the page is open.
pub(super) async fn follow(shared: Shared) {
    let mut keys = document::eval(LISTEN);
    while let Ok(key) = keys.recv::<String>().await {
        let is_on = shared.settings.peek().shortcuts;
        // A page that isn't the calendar has nothing to turn, and the form for
        // an event would lose what was written.
        let is_calendar = *shared.page.peek() == Page::Calendar;
        if is_on && is_calendar && shared.question.peek().is_none() {
            press(shared, &key);
        }
    }
}

fn press(mut shared: Shared, key: &str) {
    match key {
        "n" if !shared.accounts.peek().is_empty() => shared.new_event(),
        "t" => {
            let today = shared.today();
            shared.day.set(today);
        }
        "g" => shared.ask(Question::GoTo),
        "j" => shared.turn(true),
        "k" => shared.turn(false),
        _ => {
            let number: Option<usize> = key.parse().ok();
            let view = number.and_then(|number| View::ALL.get(number.checked_sub(1)?));
            if let Some(view) = view {
                shared.view.set(*view);
            }
        }
    }
}
