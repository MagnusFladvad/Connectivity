//! The newsletters of all accounts (sketch mail-3).

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Card, Choice, Icon, Look, Switch, Weight};
use app_ui::words;
use dioxus::prelude::*;

use super::dialogs::Question;
use super::{Page, Shared, use_loaded};
use crate::{
    Newsletter, NewsletterChange, NewsletterId, Problem, Query, Role, Verdict, Where, desk,
};

type One = (AccountInfo, Newsletter);

fn key((account, one): &One) -> (AccountId, NewsletterId) {
    (account.id.clone(), one.id.clone())
}

/// The orders, as (value, words).
const ORDERS: [(&str, &str); 5] = [
    ("frequent", "Most frequent"),
    ("unread", "Most unread"),
    ("name", "A to Z"),
    ("read", "Recently read"),
    ("received", "Recently received"),
];

fn sort(all: &mut [One], order: &str) {
    all.sort_by_key(|(_, one)| one.name.to_lowercase());
    match order {
        "frequent" => all.sort_by_key(|(_, one)| std::cmp::Reverse(one.mails)),
        "unread" => all.sort_by_key(|(_, one)| std::cmp::Reverse(one.unread)),
        "read" => all.sort_by_key(|(_, one)| std::cmp::Reverse(one.last_read)),
        "received" => all.sort_by(|(_, a), (_, b)| b.last.cmp(&a.last)),
        _ => {}
    }
}

/// Does something with a newsletter. If only a page can do it, the user gets
/// that page.
fn change(shared: Shared, (account, one): One, change: NewsletterChange, done: &str) {
    shared.act(done, async move |ready| {
        let service = ready.hub.mail(&account.id).await?;
        if let Some(page) = service.change_newsletter(&one.id, &change).await? {
            shared.ask(Question::Unsubscribe(account, one, page));
        }
        Ok(())
    });
}

#[component]
pub fn Newsletters() -> Element {
    let shared = Shared::use_it();
    let mut order = use_signal(|| "frequent".to_owned());
    let mut gone = use_signal(|| false);
    let mut chosen = use_signal(|| None::<(AccountId, NewsletterId)>);
    let loaded = use_loaded(|ready| async move { ready.hub.newsletters().await });
    let answer = loaded.read();
    let (all, failed): (Vec<One>, Vec<(AccountInfo, Problem)>) = match &*answer {
        None => {
            return rsx! {
                div { class: "page", role: "status", p { "Loading…" } }
            };
        }
        Some(Err(problem)) => {
            return rsx! {
                div { class: "page", role: "alert",
                    Card { title: "Can't show the newsletters", weight: Weight::Danger,
                        p { "{problem}" }
                        Button { label: "Try again", icon: Icon::Refresh, onclick: move |()| shared.refresh() }
                    }
                }
            };
        }
        Some(Ok(answer)) => {
            let found = answer.found.iter();
            let found = found
                .flat_map(|(account, all)| all.iter().map(|one| (account.clone(), one.clone())));
            (found.collect(), answer.failed.clone())
        }
    };
    let mut shown: Vec<One> = all
        .iter()
        .filter(|(_, one)| one.unsubscribed == gone())
        .cloned()
        .collect();
    sort(&mut shown, &order.read());
    let open = shown
        .iter()
        .find(|one| chosen.read().as_ref() == Some(&key(one)))
        .cloned();
    let tab = |label: &'static str, to: bool| {
        rsx! {
            button {
                class: "button",
                r#type: "button",
                "aria-pressed": if gone() == to { "true" } else { "false" },
                onclick: move |_| gone.set(to),
                "{label}"
            }
        }
    };
    rsx! {
        div { class: "split",
            section { class: "list", "aria-label": "Newsletters",
                div { class: "bar",
                    h2 { "Newsletters" }
                    {tab("Active", false)}
                    {tab("Unsubscribed", true)}
                }
                div { class: "bar",
                    Choice {
                        label: "Sort by",
                        options: ORDERS.map(|(value, words)| (value.to_owned(), words.to_owned())).to_vec(),
                        chosen: order(),
                        onchange: move |value| order.set(value),
                    }
                }
                for (account , problem) in failed {
                    p { key: "{account.id}", class: "empty", role: "alert", "{account.title()}: {problem}" }
                }
                if shown.is_empty() {
                    p { class: "empty", "There are no newsletters here." }
                }
                ul {
                    for (account , one) in shown {
                        li { key: "{account.id}/{one.id}",
                            button {
                                class: "row",
                                r#type: "button",
                                "aria-current": if chosen.read().as_ref() == Some(&(account.id.clone(), one.id.clone())) { "true" },
                                onclick: {
                                    let id = (account.id.clone(), one.id.clone());
                                    move |_| chosen.set(Some(id.clone()))
                                },
                                strong { "{one.name}" }
                                span { class: "quiet", "{one.unread} unread" }
                                span { class: "quiet", "{one.mails} received" }
                                span { class: "badge account", "{account.title()}" }
                            }
                        }
                    }
                }
            }
            // Another one is another element, so that it starts at its top.
            for open in [open] {
                section {
                    key: "{open.as_ref().map(key):?}",
                    class: "detail",
                    "aria-label": "Newsletter",
                    if let Some(open) = open {
                        Details { one: open }
                    } else {
                        p { class: "empty", "Choose a newsletter to see what you can do with it." }
                    }
                }
            }
        }
    }
}

#[component]
fn Details(one: One) -> Element {
    let shared = Shared::use_it();
    let mut future = use_signal(|| false);
    let mut existing = use_signal(|| true);
    let (account, about) = one.clone();
    let folders = shared.folders_of(&account.id);
    let folders: Vec<(String, String)> = desk::made_by_user(&folders)
        .filter(|folder| folder.kind == crate::Kind::Folder)
        .map(|folder| (folder.id.0.clone(), folder.name.clone()))
        .collect();
    let mut folder = use_signal({
        let first = folders.first().map(|(id, _)| id.clone());
        move || first.unwrap_or_default()
    });
    let sorted = one.clone();
    let sort_to = move |to: Option<Where>, read: bool, done: &'static str| {
        let one = sorted.clone();
        move |()| {
            let how = NewsletterChange::Sort {
                to: to.clone(),
                read,
                existing: existing(),
                new: future(),
            };
            change(shared, one.clone(), how, done);
        }
    };
    let nothing = !existing() && !future();
    let read = about.last_read.map(words::day);
    rsx! {
        div { class: "page",
            div { class: "heading",
                h2 { "{about.name}" }
                span { class: "badge account", "{account.title()}" }
            }
            p { class: "quiet", "{about.sender}. {about.mails} received, {about.unread} unread." }
            if let Some(read) = read {
                p { class: "quiet", "Last read {read}." }
            }
            div { class: "buttons",
                if about.unsubscribed {
                    p { "You have unsubscribed." }
                } else {
                    Button {
                        label: "Unsubscribe",
                        look: Look::Primary,
                        onclick: {
                            let one = one.clone();
                            move |()| change(shared, one.clone(), NewsletterChange::Unsubscribe, "")
                        },
                    }
                }
                Button {
                    label: "See its messages",
                    onclick: {
                        let (account, about) = one.clone();
                        move |()| {
                            let query = Query {
                                newsletter: Some(about.id.clone()),
                                ..Query::role(Role::All)
                            };
                            shared.go(Page::Found(Some(account.id.clone()), query));
                        }
                    },
                }
                Button {
                    label: "Block sender",
                    onclick: {
                        let (account, about) = one.clone();
                        move |()| {
                            let (account, email) = (account.id.clone(), about.sender.clone());
                            shared.act("The sender is blocked.", async move |ready| {
                                let service = ready.hub.mail(&account).await?;
                                service.set_sender(&email, Verdict::Block).await
                            });
                        }
                    },
                }
                Button {
                    label: "Not a newsletter",
                    hint: "Takes it off this list. Its messages stay.",
                    onclick: {
                        let one = one.clone();
                        move |()| change(shared, one.clone(), NewsletterChange::Forget, "Removed from the list.")
                    },
                }
            }
            Card { title: "Its messages",
                Switch { label: "Handle messages already received", on: existing(), onchange: move |on| existing.set(on) }
                Switch { label: "Do the same for future messages", on: future(), onchange: move |on| future.set(on) }
                if nothing {
                    p { role: "status", "Turn on at least one of these first." }
                } else {
                    div { class: "buttons",
                        Button { label: "Mark all as read", onclick: sort_to(None, true, "Marked as read.") }
                        Button { label: "Archive all", onclick: sort_to(Some(Where::Role(Role::Archive)), false, "Archived.") }
                        Button { label: "Trash all", look: Look::Danger, onclick: sort_to(Some(Where::Role(Role::Trash)), false, "Moved to the trash.") }
                    }
                    if !folders.is_empty() {
                        Choice {
                            label: "Folder",
                            options: folders,
                            chosen: folder(),
                            onchange: move |id| folder.set(id),
                        }
                        div { class: "buttons",
                            Button {
                                label: "Move to folder",
                                onclick: {
                                    let sort_to = sort_to.clone();
                                    move |()| {
                                        let to = Some(Where::Folder(crate::FolderId(folder())));
                                        sort_to(to, false, "Moved.")(());
                                    }
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::account;

    #[test]
    fn every_order_sorts() {
        let one = |name: &str, mails, unread, last: &str, read| {
            let one = Newsletter {
                id: NewsletterId(name.to_owned()),
                name: name.to_owned(),
                sender: String::new(),
                mails,
                unread,
                last: last.to_owned(),
                last_read: read,
                unsubscribed: false,
            };
            (account("a"), one)
        };
        let mut all = [
            one("b", 1, 1, "2026-03", None),
            one("a", 3, 0, "2026-01", Some(9)),
            one("c", 2, 2, "2026-02", Some(1)),
        ];
        for (order, wanted) in [
            ("frequent", "acb"),
            ("unread", "cba"),
            ("name", "abc"),
            ("read", "acb"),
            ("received", "bca"),
        ] {
            sort(&mut all, order);
            let names: String = all.iter().map(|(_, one)| one.name.as_str()).collect();
            assert_eq!(names, wanted, "{order}");
            assert!(ORDERS.iter().any(|(value, _)| *value == order));
        }
    }
}
