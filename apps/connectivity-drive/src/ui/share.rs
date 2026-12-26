//! Who can open an item (sketch drive-2).

use accounts_client::AccountId;
use app_ui::parts::{Button, Card, Choice, Look, Switch, TextField, Weight};
use app_ui::words;
use dioxus::prelude::*;

use super::load::use_loaded;
use super::{Here, Question, Shared, send};
use crate::{
    Access, Invite, ItemId, LinkSettings, Person, Problem, PublicLink, Role, Sharing, described,
};

fn roles() -> Vec<(String, String)> {
    [("view", "View"), ("edit", "Edit")]
        .map(|(value, name)| (value.to_owned(), name.to_owned()))
        .to_vec()
}

fn role(value: &str) -> Role {
    if value == "edit" {
        Role::Edit
    } else {
        Role::View
    }
}

#[component]
pub fn SharePage(account: AccountId, item: ItemId) -> Element {
    let shared = Shared::use_it();
    let read = use_loaded(move |ready| {
        let (account, item) = (account.clone(), item.clone());
        async move {
            let info = ready.hub.find_account(&account.0).await?;
            let files = ready.hub.files(&account).await?;
            let (item, sharing) = futures_util::join!(files.item(&item), files.sharing(&item));
            Ok::<_, Problem>((
                Here {
                    account: info,
                    item: item?,
                },
                sharing?,
            ))
        }
    });
    let answer = read.read();
    let (here, sharing) = match &*answer {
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
                            Button { label: "Try again", onclick: move |()| shared.refresh() }
                            Button { label: "Go back", onclick: move |()| shared.back() }
                        }
                    }
                }
            };
        }
        Some(Ok((here, sharing))) => (here.clone(), sharing.clone()),
    };
    let is_shared = !sharing.people.is_empty() || sharing.link.is_some();
    rsx! {
        div { class: "page",
            div { class: "heading",
                h2 { "Share {here.item.name}" }
                if is_shared {
                    Button {
                        label: "Stop sharing",
                        look: Look::Danger,
                        onclick: {
                            let here = here.clone();
                            move |()| shared.ask(Question::StopSharing(here.clone()))
                        },
                    }
                }
                Button { label: "Go back", onclick: move |()| shared.back() }
            }
            p { "From " span { class: "badge", "{here.account.title()}" } }
            div { class: "cards",
                div { class: "stack",
                    InviteCard { here: here.clone() }
                    People { here: here.clone(), sharing: sharing.clone() }
                }
                LinkCard { key: "{sharing.link.is_some()}", here, link: sharing.link }
            }
        }
    }
}

#[component]
fn InviteCard(here: Here) -> Element {
    let shared = Shared::use_it();
    let mut email = use_signal(String::new);
    let mut may = use_signal(|| "view".to_owned());
    let mut message = use_signal(String::new);
    let mut names_item = use_signal(|| false);
    let invite = move |()| {
        let invite = Invite {
            email: email().trim().to_owned(),
            role: role(&may()),
            message: Some(message()),
            names_item: names_item(),
        };
        let (account, id) = (here.account.id.clone(), here.item.id.clone());
        let (invited, was_invited) = tokio::sync::oneshot::channel();
        shared.act("Invited.", async move |ready| {
            ready
                .hub
                .files(&account)
                .await?
                .invite(&id, &invite)
                .await?;
            let _ = invited.send(());
            Ok(())
        });
        // Kept if it fails, so that nothing has to be typed again. The card
        // may be gone before the answer comes, and this goes with it.
        spawn(async move {
            if was_invited.await.is_ok() {
                email.set(String::new());
                message.set(String::new());
            }
        });
    };
    rsx! {
        Card { title: "Invite someone", weight: Weight::Strong,
            TextField {
                label: "Email",
                kind: "email",
                value: email(),
                oninput: move |text| email.set(text),
                onenter: invite.clone(),
            }
            Choice {
                label: "They can",
                options: roles(),
                chosen: may(),
                onchange: move |value| may.set(value),
            }
            TextField {
                label: "Message",
                value: message(),
                hint: "It is in the email, so the service can read it.",
                oninput: move |text| message.set(text),
            }
            Switch {
                label: "Include the name in the email",
                hint: "The service can then read the name.",
                on: names_item(),
                onchange: move |on| names_item.set(on),
            }
            div { class: "buttons",
                Button { label: "Invite", look: Look::Primary, onclick: invite }
            }
        }
    }
}

#[component]
fn People(here: Here, sharing: Sharing) -> Element {
    rsx! {
        Card { title: "People with access",
            if sharing.people.is_empty() {
                p { class: "quiet", "Nobody else." }
            }
            ul {
                for person in sharing.people {
                    li { key: "{person.id}", PersonLine { here: here.clone(), person } }
                }
            }
        }
    }
}

#[component]
fn PersonLine(here: Here, person: Person) -> Element {
    let shared = Shared::use_it();
    let (account, id) = (here.account.id.clone(), here.item.id.clone());
    let state = described::access(person.access);
    let with = {
        let person = person.clone();
        move || (account.clone(), id.clone(), person.clone())
    };
    let (change, again, let_in, remove) = (with.clone(), with.clone(), with.clone(), with);
    rsx! {
        Choice {
            label: "{person.email} can",
            options: roles(),
            chosen: described::role(person.role),
            onchange: move |value: String| {
                let (account, id, person) = change();
                shared.act("Changed.", async move |ready| {
                    ready.hub.files(&account).await?.set_role(&id, &person, role(&value)).await
                });
            },
        }
        div { class: "heading",
            p { class: "quiet", "Status: {state}." }
            div { class: "buttons",
                if person.access == Access::CanBeLetIn {
                    Button {
                        label: "Let in",
                        look: Look::Primary,
                        hint: "Gives {person.email} access",
                        onclick: move |()| {
                            let (account, id, person) = let_in();
                            shared.act("They have access.", async move |ready| {
                                ready.hub.files(&account).await?.let_in(&id, &person).await
                            });
                        },
                    }
                }
                if matches!(person.access, Access::Invited | Access::NeedsAccount) {
                    Button {
                        label: "Send again",
                        hint: "Sends {person.email} the invitation again",
                        onclick: move |()| {
                            let (account, id, person) = again();
                            shared.act("The invitation is sent again.", async move |ready| {
                                ready.hub.files(&account).await?.invite_again(&id, &person).await
                            });
                        },
                    }
                }
                Button {
                    label: "Remove",
                    look: Look::Danger,
                    hint: "Ends the access of {person.email}",
                    onclick: move |()| {
                        let (account, id, person) = remove();
                        shared.act("Removed.", async move |ready| {
                            ready.hub.files(&account).await?.remove_person(&id, &person).await
                        });
                    },
                }
            }
        }
    }
}

fn set_link(shared: Shared, here: &Here, settings: LinkSettings, done: &str) {
    let (account, id) = (here.account.id.clone(), here.item.id.clone());
    shared.act(done, async move |ready| {
        let files = ready.hub.files(&account).await?;
        files.set_link(&id, &settings).await.map(|_| ())
    });
}

#[component]
fn LinkCard(here: Here, link: Option<PublicLink>) -> Element {
    let shared = Shared::use_it();
    let is_folder = here.item.is_folder();
    let turn = {
        let here = here.clone();
        move |on: bool| {
            if on {
                let settings = LinkSettings {
                    role: Role::View,
                    password: None,
                    ends: None,
                };
                set_link(shared, &here, settings, "Anyone with the link can view it.");
            } else {
                let (account, id) = (here.account.id.clone(), here.item.id.clone());
                shared.act("The link does not work any more.", async move |ready| {
                    ready.hub.files(&account).await?.remove_link(&id).await
                });
            }
        }
    };
    rsx! {
        Card { title: "Link",
            Switch {
                label: "Anyone with the link",
                hint: "A link that is turned on again has another address.",
                on: link.is_some(),
                onchange: turn,
            }
            if let Some(link) = link {
                p { class: "box link", "{link.url}" }
                div { class: "buttons",
                    Button {
                        label: "Copy link",
                        look: Look::Primary,
                        onclick: {
                            let url = link.url.clone();
                            move |()| send::copy(shared, &url, "The link is copied.")
                        },
                    }
                }
                p { class: "quiet", "Opened {link.opened} times." }
                LinkOptions { here, link }
                if is_folder {
                    p { class: "quiet", "With \"Edit\", others can also upload to the folder." }
                }
            }
        }
    }
}

#[component]
fn LinkOptions(here: Here, link: PublicLink) -> Element {
    let shared = Shared::use_it();
    let mut may = use_signal(|| described::role(link.role).to_owned());
    let mut password = use_signal(|| link.password.clone().unwrap_or_default());
    let mut ends = use_signal(|| link.ends.map(words::day).unwrap_or_default());
    let mut mistake = use_signal(|| None::<String>);
    let save = move |()| {
        let day = ends();
        let ends = if day.is_empty() {
            Ok(None)
        } else {
            crate::mcp::end_of_day(&day).map(Some)
        };
        let ends = match ends {
            Ok(ends) => ends,
            Err(problem) => return mistake.set(Some(problem.to_string())),
        };
        mistake.set(None);
        let settings = LinkSettings {
            role: role(&may()),
            password: Some(password()).filter(|password| !password.is_empty()),
            ends,
        };
        set_link(shared, &here, settings, "The link is changed.");
    };
    rsx! {
        Choice {
            label: "Link allows",
            options: roles(),
            chosen: may(),
            onchange: move |value| may.set(value),
        }
        TextField {
            label: "Password",
            value: password(),
            hint: "Empty for none. Visitors must type it.",
            oninput: move |text| password.set(text),
        }
        TextField {
            label: "Ends on",
            kind: "date",
            value: ends(),
            hint: "Empty for never.",
            error: mistake(),
            oninput: move |text| ends.set(text),
        }
        div { class: "buttons",
            Button { label: "Save link settings", onclick: save }
        }
    }
}
