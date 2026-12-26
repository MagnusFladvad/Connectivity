//! The search form (sketch mail-3).

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Card, Check, Choice, Look, TextField};
use dioxus::prelude::*;

use super::{Page, Shared};
use crate::services::{Extra, has, has_role};
use crate::{Address, AddressId, Problem, Query, Role, Where, desk};

/// What the user typed.
#[derive(Clone, Debug, Default, PartialEq)]
struct Typed {
    account: String,
    words: String,
    from: String,
    to: String,
    subject: String,
    begin: String,
    end: String,
    folder: String,
    address: String,
    unread: bool,
    files: bool,
    starred: bool,
}

impl Typed {
    fn query(&self) -> Result<Query, Problem> {
        let text = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        let day = |day: &str, end| {
            let day = text(day).map(|day| desk::time(&day, end));
            day.transpose()
        };
        let role = Role::ALL.iter().find(|(_, name)| *name == self.folder);
        let place = match role {
            Some((role, _)) => Where::Role(*role),
            None if self.folder.is_empty() => Where::Role(Role::All),
            None => Where::Folder(crate::FolderId(self.folder.clone())),
        };
        let query = Query {
            words: text(&self.words),
            from: text(&self.from),
            to: text(&self.to),
            subject: text(&self.subject),
            begin: day(&self.begin, false)?,
            end: day(&self.end, true)?,
            address: text(&self.address).map(AddressId),
            unread: self.unread,
            files: self.files,
            starred: self.starred,
            ..Query::all(place)
        };
        if query == Query::role(Role::All) {
            return Err(Problem::Other("Write what to search for first.".to_owned()));
        }
        Ok(query)
    }
}

#[component]
pub fn SearchForm() -> Element {
    let shared = Shared::use_it();
    let mut typed = use_signal(Typed::default);
    let mut mistake = use_signal(|| None::<String>);
    let mut tips = use_signal(|| false);
    let accounts = shared.accounts.read().clone();
    let now = typed();
    let account = AccountId(now.account.clone());
    let one = !now.account.is_empty();
    let addresses = use_resource(move || {
        let (ready, account) = (shared.ready.peek().clone(), typed.read().account.clone());
        async move {
            if account.is_empty() {
                return Vec::new();
            }
            let Some(ready) = ready else {
                return Vec::new();
            };
            match ready.hub.mail(&AccountId(account)).await {
                Ok(service) => service.addresses().await.unwrap_or_default(),
                Err(_) => Vec::new(),
            }
        }
    });
    let addresses: Vec<Address> = addresses.read().clone().unwrap_or_default();
    let mut folders: Vec<(String, String)> = Role::ALL
        .iter()
        .filter(|(role, _)| *role != Role::All)
        .filter(|(role, _)| {
            let mut chosen = accounts.iter().filter(|a| !one || a.id == account);
            chosen.any(|a| has_role(a.service, *role))
        })
        .map(|(_, name)| ((*name).to_owned(), (*name).to_owned()))
        .collect();
    folders.insert(0, (String::new(), "All mail".to_owned()));
    if one {
        let own = shared.folders_of(&account);
        let own = desk::made_by_user(&own).map(|folder| {
            let kind = if folder.kind == crate::Kind::Label {
                "Label"
            } else {
                "Folder"
            };
            (folder.id.0.clone(), format!("{kind}: {}", folder.name))
        });
        folders.extend(own);
    }
    // What the chosen accounts can't do.
    let only_outside: Vec<String> = accounts
        .iter()
        .filter(|a| !one || a.id == account)
        .filter(|a| !has(a.service, Extra::SearchText).shown())
        .map(AccountInfo::title)
        .collect();
    let search = move |()| {
        let typed = typed();
        match typed.query() {
            Ok(query) => {
                let account = (!typed.account.is_empty()).then_some(AccountId(typed.account));
                shared.go(Page::Found(account, query));
            }
            Err(problem) => mistake.set(Some(problem.to_string())),
        }
    };
    let field =
        |label: &'static str, kind: &'static str, value: String, set: fn(&mut Typed, String)| {
            rsx! {
                TextField {
                    label,
                    kind,
                    value,
                    oninput: move |text| set(&mut typed.write(), text),
                    onenter: search,
                }
            }
        };
    let mut all = vec![(String::new(), "All accounts".to_owned())];
    all.extend(accounts.iter().map(|a| (a.id.0.clone(), a.title())));
    rsx! {
        div { class: "page narrow",
            h2 { "Search" }
            p { class: "quiet", "One search for all accounts, or only one. Results show which account they come from." }
            Choice {
                label: "Search in",
                options: all,
                chosen: now.account.clone(),
                onchange: move |account| {
                    let mut typed = typed.write();
                    typed.account = account;
                    // Folders and addresses belong to an account.
                    typed.folder.clear();
                    typed.address.clear();
                },
            }
            {field("Words", "text", now.words.clone(), |typed, text| typed.words = text)}
            div { class: "pair",
                {field("Sender", "text", now.from.clone(), |typed, text| typed.from = text)}
                {field("Recipient", "text", now.to.clone(), |typed, text| typed.to = text)}
            }
            {field("Words in the subject", "text", now.subject.clone(), |typed, text| typed.subject = text)}
            div { class: "pair",
                {field("From date", "date", now.begin.clone(), |typed, text| typed.begin = text)}
                {field("To date", "date", now.end.clone(), |typed, text| typed.end = text)}
            }
            Card { title: "Where",
                Choice {
                    label: "Folder or label",
                    options: folders,
                    chosen: now.folder.clone(),
                    onchange: move |folder| typed.write().folder = folder,
                }
                if one {
                    Choice {
                        label: "Address",
                        options: std::iter::once((String::new(), "All addresses".to_owned()))
                            .chain(addresses.iter().map(|a| (a.id.0.clone(), a.email.clone())))
                            .collect::<Vec<_>>(),
                        chosen: now.address.clone(),
                        onchange: move |address| typed.write().address = address,
                    }
                } else {
                    p { class: "quiet", "Choose one account to search in its own folders, labels and addresses." }
                }
            }
            Card { title: "Only show",
                Check { label: "Unread", checked: now.unread, onchange: move |on| typed.write().unread = on }
                Check { label: "Has file", checked: now.files, onchange: move |on| typed.write().files = on }
                Check { label: "Starred or flagged", checked: now.starred, onchange: move |on| typed.write().starred = on }
            }
            if let Some(mistake) = mistake() {
                p { role: "alert", "{mistake}" }
            }
            div { class: "buttons",
                Button { label: "Search", look: Look::Primary, onclick: search }
                Button {
                    label: "Clear",
                    onclick: move |()| {
                        typed.set(Typed::default());
                        mistake.set(None);
                    },
                }
                Button { label: "Search tips", onclick: move |()| tips.toggle() }
            }
            if tips() {
                ul { class: "box tips",
                    for name in only_outside {
                        li { key: "{name}", "In {name}, words are searched for only in subjects, names and addresses, not in the text of the mails." }
                    }
                    li { "Several words must all be there." }
                    li { "Leave fields empty that don't matter." }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_needs_something_to_search_for() {
        assert!(Typed::default().query().is_err());
        let query = Typed {
            words: " trip ".to_owned(),
            folder: "Archive".to_owned(),
            end: "2026-12-31".to_owned(),
            ..Typed::default()
        }
        .query()
        .expect("a query");
        assert_eq!(query.words.as_deref(), Some("trip"));
        assert_eq!(query.place, Where::Role(Role::Archive));
        assert!(query.end.is_some() && query.begin.is_none());
        let folder = Typed {
            folder: "abc==".to_owned(),
            ..Typed::default()
        };
        let place = folder.query().expect("a query").place;
        assert_eq!(place, Where::Folder(crate::FolderId("abc==".to_owned())));
    }
}
