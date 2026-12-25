//! The settings of an account at its service (sketch mail-6).

use accounts_client::AccountId;
use app_ui::parts::{Button, Card, Choice, Icon, Line, LinkButton, Look, Switch, Weight};
use dioxus::prelude::*;

use super::dialogs::Question;
use super::{Page, Shared, use_loaded, website};
use crate::{
    Address, Filter, Folder, Group, Kind, MailService, Problem, SenderRule, Setting, desk,
};

/// Everything the page shows.
#[derive(Clone, Debug, PartialEq)]
struct All {
    settings: Vec<Setting>,
    addresses: Vec<Address>,
    folders: Vec<Folder>,
    filters: Vec<Filter>,
    rules: Vec<SenderRule>,
}

async fn read(service: &dyn MailService) -> Result<All, Problem> {
    let (settings, addresses, folders, filters, rules) = futures_util::try_join!(
        service.settings(),
        service.addresses(),
        service.folders(),
        service.filters(),
        service.sender_rules(),
    )?;
    Ok(All {
        settings,
        addresses,
        folders,
        filters,
        rules,
    })
}

#[component]
pub fn SettingsPage(account: AccountId) -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    let here = account.clone();
    let loaded = use_loaded(move |ready| {
        let account = here.clone();
        async move { read(&*ready.hub.mail(&account).await?).await }
    });
    let service = accounts.iter().find(|a| a.id == account).map(|a| a.service);
    let options: Vec<(String, String)> = accounts
        .iter()
        .map(|account| (account.id.0.clone(), account.name.clone()))
        .collect();
    rsx! {
        div { class: "page",
            h2 { "Settings" }
            div { class: "box",
                Choice {
                    label: "Settings for this account only",
                    options,
                    chosen: account.0.clone(),
                    onchange: move |id| shared.go(Page::Settings(AccountId(id))),
                }
            }
            match &*loaded.read() {
                None => rsx! { p { role: "status", "Loading…" } },
                Some(Err(problem)) => rsx! {
                    div { role: "alert",
                        Card { title: "Can't show the settings", weight: Weight::Danger,
                            p { "{problem}" }
                            Button { label: "Try again", icon: Icon::Refresh, onclick: move |()| shared.refresh() }
                        }
                    }
                },
                Some(Ok(all)) => rsx! { Everything { account: account.clone(), all: all.clone() } },
            }
            if let Some(service) = service {
                p { class: "quiet", "The service's own page has more settings, such as keys, domains and automatic replies." }
                div { class: "buttons",
                    LinkButton { label: "All settings in the browser", href: "{website(service)}" }
                }
            }
        }
    }
}

/// Changes one thing of the account.
fn act<F>(
    shared: Shared,
    account: &AccountId,
    done: &str,
    how: impl FnOnce(std::sync::Arc<dyn MailService>) -> F + 'static,
) where
    F: Future<Output = Result<(), Problem>> + 'static,
{
    let account = account.clone();
    shared.act(done, async move |ready| {
        how(ready.hub.mail(&account).await?).await
    });
}

#[component]
fn Everything(account: AccountId, all: All) -> Element {
    let groups = Group::ALL.map(|(group, name)| {
        let of = all.settings.iter().filter(|setting| setting.group == group);
        (name, of.cloned().collect::<Vec<_>>())
    });
    let own: Vec<Folder> = desk::made_by_user(&all.folders).cloned().collect();
    rsx! {
        div { class: "cards",
            for (name , settings) in groups.into_iter().filter(|(_, all)| !all.is_empty()) {
                Card { key: "{name}", title: name,
                    for setting in settings {
                        One { key: "{setting.id}", account: account.clone(), setting }
                    }
                }
            }
            Addresses { account: account.clone(), addresses: all.addresses }
            Folders { account: account.clone(), folders: own }
            Filters { account: account.clone(), filters: all.filters }
            Rules { account, rules: all.rules }
        }
    }
}

#[component]
fn One(account: AccountId, setting: Setting) -> Element {
    let shared = Shared::use_it();
    let id = setting.id;
    let change = move |value: String| {
        act(shared, &account, "Saved.", async move |service| {
            service.change_setting(id, &value).await
        });
    };
    let options = |setting: &Setting| -> Vec<(String, String)> {
        let values = setting.values.iter();
        values
            .map(|(v, words)| ((*v).to_owned(), (*words).to_owned()))
            .collect()
    };
    let hint = setting.paid.then(|| "Needs a paid plan".to_owned());
    if setting.is_switch() {
        return rsx! {
            Switch {
                label: setting.name,
                on: setting.is_on(),
                hint,
                onchange: move |on| change(if on { "on" } else { "off" }.to_owned()),
            }
        };
    }
    rsx! {
        Choice {
            label: setting.name,
            options: options(&setting),
            chosen: setting.value.clone(),
            onchange: change,
        }
    }
}

#[component]
fn Addresses(account: AccountId, addresses: Vec<Address>) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Card { title: "Addresses and signature",
            for address in addresses {
                Line { key: "{address.id}", label: address.email.clone(), value: address.name.clone(),
                    Button {
                        label: "Edit",
                        hint: "Name and signature of {address.email}",
                        onclick: {
                            let account = account.clone();
                            move |()| shared.ask(Question::EditAddress(account.clone(), address.clone()))
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn Folders(account: AccountId, folders: Vec<Folder>) -> Element {
    let shared = Shared::use_it();
    let new = |kind: Kind| {
        let account = account.clone();
        move |()| shared.ask(Question::NewFolder(account.clone(), kind))
    };
    let ask = |question: Question| move |()| shared.ask(question.clone());
    rsx! {
        Card { title: "Folders and labels",
            for folder in folders {
                Line {
                    key: "{folder.id}",
                    label: if folder.kind == Kind::Label { "Label: {folder.name}" } else { "Folder: {folder.name}" },
                    Button {
                        label: "Rename",
                        hint: "Rename {folder.name}",
                        onclick: ask(Question::RenameFolder(account.clone(), folder.clone())),
                    }
                    Button {
                        label: "Delete",
                        hint: "Delete {folder.name}",
                        look: Look::Danger,
                        onclick: ask(Question::DeleteFolder(account.clone(), folder.clone())),
                    }
                }
            }
            div { class: "buttons",
                Button { label: "New folder", onclick: new(Kind::Folder) }
                Button { label: "New label", onclick: new(Kind::Label) }
            }
        }
    }
}

#[component]
fn Filters(account: AccountId, filters: Vec<Filter>) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Card { title: "Filters",
            for filter in filters {
                div { key: "{filter.id}", class: "with-button",
                    Switch {
                        label: filter.name.clone(),
                        on: filter.on,
                        onchange: {
                            let (account, id) = (account.clone(), filter.id.clone());
                            move |on| {
                                let id = id.clone();
                                act(shared, &account, "Saved.", async move |service| {
                                    service.switch_filter(&id, on).await
                                });
                            }
                        },
                    }
                    Button {
                        label: "Delete",
                        hint: "Delete the filter {filter.name}",
                        look: Look::Danger,
                        onclick: {
                            let (account, id) = (account.clone(), filter.id.clone());
                            move |()| {
                                let id = id.clone();
                                act(shared, &account, "The filter is deleted.", async move |service| {
                                    service.delete_filter(&id).await
                                });
                            }
                        },
                    }
                }
            }
            div { class: "buttons",
                Button {
                    label: "New filter",
                    onclick: move |()| {
                        let none = String::new;
                        shared.ask(Question::NewFilter(account.clone(), none(), none()));
                    },
                }
            }
        }
    }
}

#[component]
fn Rules(account: AccountId, rules: Vec<SenderRule>) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Card { title: "Spam, block and allow lists",
            for rule in rules {
                Line { key: "{rule.id}", label: rule.sender.clone(), value: rule.verdict.name(),
                    Button {
                        label: "Remove",
                        hint: "Remove the rule for {rule.sender}",
                        onclick: {
                            let (account, id) = (account.clone(), rule.id.clone());
                            move |()| {
                                let id = id.clone();
                                act(shared, &account, "The rule is gone.", async move |service| {
                                    service.forget_sender(&id).await
                                });
                            }
                        },
                    }
                }
            }
            div { class: "buttons",
                Button {
                    label: "Add a sender",
                    onclick: move |()| shared.ask(Question::NewRule(account.clone())),
                }
            }
        }
    }
}
