//! A list of mails, and what is picked in it (sketch mail-1).

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Card, Check, Icon, LinkButton, Look, Menu, MenuEntry, Weight};
use app_ui::words;
use chrono::{Local, TimeZone};
use dioxus::prelude::*;

use super::reading::{Reading, Several};
use super::{Here, Page, Shared, browser, compose, use_loaded};
use crate::services::website;
use crate::{Mail, Mails, Problem, Query, Ready, Role};

/// The time of a mail, short: the hour today, else the day.
fn when(time: i64) -> String {
    let shown = |time: i64| Local.timestamp_opt(time, 0).earliest();
    let (Some(then), now) = (shown(time), Local::now()) else {
        return String::new();
    };
    if then.date_naive() == now.date_naive() {
        then.format("%H:%M").to_string()
    } else {
        words::day(time)
    }
}

/// The people a list shows: who it is from, or who it is to for one's own.
fn who(mail: &Mail) -> String {
    if !mail.own {
        return mail.from.shown().to_owned();
    }
    let to: Vec<&str> = mail.to.iter().map(crate::Person::shown).collect();
    if to.is_empty() {
        "To nobody yet".to_owned()
    } else {
        format!("To {}", to.join(", "))
    }
}

/// The subject, and what else there is to know, in words.
fn what(mail: &Mail) -> String {
    let subject = if mail.subject.trim().is_empty() {
        "No subject"
    } else {
        mail.subject.trim()
    };
    let facts = [
        (mail.unread, "Unread"),
        (mail.files > 0, "Has file"),
        (mail.is_in(Role::Starred), "Starred"),
        (mail.answered, "Answered"),
        (mail.forwarded, "Forwarded"),
        (mail.is_draft(), "Draft"),
        (mail.warning.is_some(), "Suspicious"),
    ];
    let facts: Vec<&str> = facts
        .into_iter()
        .filter(|(is, _)| *is)
        .map(|(_, word)| word)
        .collect();
    if facts.is_empty() {
        subject.to_owned()
    } else {
        format!("{subject}. {}", facts.join(". "))
    }
}

async fn read(
    ready: Ready,
    page: Page,
    narrowed: super::Narrowed,
    pages: usize,
) -> Result<Mails, Problem> {
    let (account, query) = match page {
        Page::All(role) => (narrowed.account, Query::role(role)),
        Page::In(account, place, _) => (Some(account), Query::all(place)),
        Page::Found(account, query) => {
            // The next letter may follow.
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            (narrowed.account.or(account), query)
        }
        _ => return Err(Problem::Gone),
    };
    let account = match account {
        Some(id) => Some(ready.hub.find_account(Some(&id.0)).await?),
        None => None,
    };
    let query = Query {
        unread: query.unread || narrowed.unread,
        files: query.files || narrowed.files,
        starred: query.starred || narrowed.starred,
        oldest_first: narrowed.oldest_first,
        ..query
    };
    ready.hub.list(account.as_ref(), &query, pages).await
}

fn toggle(mut shared: Shared, here: &Here) {
    let mut picked = shared.picked.write();
    match picked.iter().position(|one| one.key() == here.key()) {
        Some(at) => drop(picked.remove(at)),
        None => picked.push(here.clone()),
    }
}

/// Opens a mail: for reading, or for writing if it is a draft.
pub(super) fn open(mut shared: Shared, here: &Here) {
    if here.mail.is_draft() && !here.mail.is_in(Role::Trash) {
        compose::open_draft(shared, here.clone());
    } else {
        shared.picked.set(Vec::new());
        shared.open.set(Some(here.clone()));
    }
}

/// Keeps what is open and picked as it is now. What is gone from the list
/// isn't picked any more, but stays open.
fn keep(mut shared: Shared, listed: &[Here]) {
    let find = |here: &Here| listed.iter().find(|one| one.key() == here.key());
    let before = shared.picked.peek().clone();
    let now: Vec<Here> = before.iter().filter_map(find).cloned().collect();
    if now != before {
        shared.picked.set(now);
    }
    let open = shared.open.peek().clone();
    if let Some(found) = open.as_ref().and_then(find)
        && open.as_ref() != Some(found)
    {
        shared.open.set(Some(found.clone()));
    }
    shared.listed.set(listed.to_vec());
}

#[component]
pub fn Listing(page: ReadSignal<Page>) -> Element {
    let shared = Shared::use_it();
    let mut pages = use_signal(|| 1_usize);
    // Another search starts at its first page.
    use_effect(move || {
        let _ = page.read();
        pages.set(1);
    });
    let loaded = use_loaded(move |ready| read(ready, page(), (shared.narrowed)(), pages()));
    use_effect(move || {
        if let Some(Ok(mails)) = &*loaded.read() {
            keep(shared, &here(mails));
        }
    });
    let answer = loaded.read();
    let mails = match &*answer {
        None => {
            return rsx! {
                div { class: "page", role: "status", p { "Loading…" } }
            };
        }
        Some(Err(problem)) => {
            return rsx! {
                div { class: "page", role: "alert",
                    Card { title: "Can't show this", weight: Weight::Danger,
                        p { "{problem}" }
                        div { class: "buttons",
                            Button { label: "Try again", icon: Icon::Refresh, onclick: move |()| shared.refresh() }
                            Button { label: "Go back", onclick: move |()| shared.back() }
                        }
                    }
                }
            };
        }
        Some(Ok(mails)) => mails.clone(),
    };
    let listed = here(&mails);
    let picked = shared.picked.read().clone();
    let open = shared.open.read().clone();
    let name = page.read().name();
    let several = shared.accounts.read().len() > 1 && page.read().account().is_none();
    rsx! {
        div { class: "split",
            section { class: "list", "aria-label": "{name}",
                Head { name: name.clone(), listed: listed.clone(), several }
                for (account , problem) in mails.failed.clone() {
                    Failed { key: "{account.id}", account, problem }
                }
                if listed.is_empty() && mails.failed.is_empty() {
                    p { class: "empty", "There is no mail here." }
                }
                ul {
                    for one in listed.clone() {
                        Row {
                            key: "{one.key()}",
                            ticked: picked.iter().any(|p| p.key() == one.key()),
                            current: picked.is_empty() && open.as_ref().is_some_and(|o| o.key() == one.key()),
                            several,
                            here: one,
                        }
                    }
                }
                if mails.more {
                    div { class: "bar",
                        p { class: "quiet", role: "status", "{listed.len()} of {mails.total} shown" }
                        Button { label: "Show more", onclick: move |()| pages += 1 }
                    }
                }
            }
            // Another mail is another element, so that it starts at its top.
            for open in [open] {
                section {
                    key: "{open.as_ref().map(Here::key).unwrap_or_default()}",
                    class: "detail",
                    "aria-label": "Message",
                    if !picked.is_empty() {
                        Several { picked: picked.clone(), page: page() }
                    } else if let Some(open) = open {
                        Reading { here: open }
                    } else {
                        p { class: "empty", "Choose a message to read it." }
                    }
                }
            }
        }
    }
}

fn here(mails: &Mails) -> Vec<Here> {
    let mails = mails.found.iter();
    mails
        .map(|(account, mail)| Here {
            account: account.clone(),
            mail: mail.clone(),
        })
        .collect()
}

/// One mail of the list.
#[component]
fn Row(here: Here, ticked: bool, current: bool, several: bool) -> Element {
    let shared = Shared::use_it();
    let mail = &here.mail;
    let (who, what) = (who(mail), what(mail));
    rsx! {
        li { class: "item",
            input {
                r#type: "checkbox",
                "aria-label": "Select {who}: {what}",
                checked: ticked,
                onchange: {
                    let here = here.clone();
                    move |_| toggle(shared, &here)
                },
            }
            button {
                class: if mail.unread { "row unread" } else { "row" },
                r#type: "button",
                "aria-current": if current { "true" },
                onclick: {
                    let here = here.clone();
                    move |_| open(shared, &here)
                },
                span { class: "who", "{who}" }
                span { class: "quiet", "{when(mail.time)}" }
                span { class: "quiet what", "{what}" }
                if several {
                    span { class: "badge account", "{here.account.title()}" }
                }
            }
        }
    }
}

/// An account that couldn't answer (sketch mail-6).
#[component]
fn Failed(account: AccountInfo, problem: Problem) -> Element {
    let shared = Shared::use_it();
    let mut details = use_signal(|| false);
    let text = problem.to_string();
    rsx! {
        div { class: "page", role: "alert",
            Card { title: "{account.title()} does not answer", weight: Weight::Danger,
                p { "The mail of the other accounts is shown." }
                div { class: "buttons",
                    Button { label: "Try again", icon: Icon::Refresh, onclick: move |()| shared.refresh() }
                    LinkButton { label: "Open in browser", href: website(account.service) }
                    Button {
                        label: if details() { "Hide details" } else { "Show details" },
                        onclick: move |()| details.toggle(),
                    }
                }
                if details() {
                    p { "{text}" }
                    div { class: "buttons",
                        Button {
                            label: "Copy details",
                            icon: Icon::Copy,
                            onclick: move |()| browser::copy(shared, &text, "The details are copied."),
                        }
                    }
                }
            }
        }
    }
}

/// The controls above the list.
#[component]
fn Head(name: String, listed: Vec<Here>, several: bool) -> Element {
    let mut shared = Shared::use_it();
    let narrowed = (shared.narrowed)();
    let picked = shared.picked.read().len();
    let all = picked > 0 && picked == listed.len();
    let accounts = shared.accounts.read().clone();
    let filters = [narrowed.unread, narrowed.files, narrowed.starred];
    let filters = filters.iter().filter(|on| **on).count();
    rsx! {
        div { class: "bar",
            h2 { "{name}" }
            if several {
                select {
                    class: "input",
                    "aria-label": "Account",
                    onchange: move |event: FormEvent| {
                        let chosen = event.value();
                        let chosen = (!chosen.is_empty()).then_some(AccountId(chosen));
                        shared.narrowed.write().account = chosen;
                    },
                    option { value: "", selected: narrowed.account.is_none(), "All accounts" }
                    for account in accounts {
                        option {
                            key: "{account.id}",
                            value: "{account.id}",
                            selected: narrowed.account.as_ref() == Some(&account.id),
                            "{account.title()}"
                        }
                    }
                }
            }
        }
        div { class: "bar",
            Check {
                label: "Select all",
                checked: all,
                onchange: move |on| shared.picked.set(if on { listed.clone() } else { Vec::new() }),
            }
            Menu { label: if filters > 0 { "Filter ({filters})" } else { "Filter" },
                MenuEntry {
                    label: if narrowed.unread { "Unread: on" } else { "Unread: off" },
                    onclick: move |()| {
                        let on = shared.narrowed.peek().unread;
                        shared.narrowed.write().unread = !on;
                    },
                }
                MenuEntry {
                    label: if narrowed.files { "Has file: on" } else { "Has file: off" },
                    onclick: move |()| {
                        let on = shared.narrowed.peek().files;
                        shared.narrowed.write().files = !on;
                    },
                }
                MenuEntry {
                    label: if narrowed.starred { "Starred: on" } else { "Starred: off" },
                    onclick: move |()| {
                        let on = shared.narrowed.peek().starred;
                        shared.narrowed.write().starred = !on;
                    },
                }
            }
            Button {
                label: if narrowed.oldest_first { "Oldest first" } else { "Newest first" },
                look: Look::Plain,
                hint: "Change the order",
                onclick: move |()| {
                    let on = shared.narrowed.peek().oldest_first;
                    shared.narrowed.write().oldest_first = !on;
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Person;

    #[test]
    fn a_row_says_everything_in_words() {
        let person = |name: &str| Person {
            name: name.to_owned(),
            email: format!("{name}@example.org"),
        };
        let mut mail = Mail {
            subject: "Trip".to_owned(),
            from: person("ada"),
            to: vec![person("bo"), person("cy")],
            unread: true,
            files: 1,
            ..Mail::default()
        };
        assert_eq!(
            (&*who(&mail), &*what(&mail)),
            ("ada", "Trip. Unread. Has file")
        );
        mail.own = true;
        assert_eq!(who(&mail), "To bo, cy");
        mail = Mail::default();
        mail.own = true;
        assert_eq!(
            (&*who(&mail), &*what(&mail)),
            ("To nobody yet", "No subject")
        );
    }

    #[test]
    fn times_are_short() {
        let now = Local::now().timestamp();
        assert_eq!(when(now).len(), "14:05".len());
        assert_eq!(when(1_760_000_000).len(), "2025-10-09".len());
    }
}
