//! The questions about folders, filters, senders and addresses.

use accounts_client::AccountId;
use app_ui::parts::{Check, Choice, TextField};
use dioxus::prelude::*;

use super::Shared;
use super::dialogs::Ask;
use crate::{
    Address, Condition, Folder, FolderId, Kind, Look, NewFilter, Problem, Then, Verdict, html,
    letter,
};

/// Makes a folder or label, or renames `folder`.
#[component]
pub fn FolderName(account: AccountId, kind: Kind, folder: Option<Folder>) -> Element {
    let shared = Shared::use_it();
    let what = if kind == Kind::Label {
        "label"
    } else {
        "folder"
    };
    let folders = shared.folders_of(&account);
    // Only its own name: that of the folder it is in stays.
    let own = folder.as_ref().map(|folder| {
        let above = folders
            .iter()
            .find(|one| Some(&one.id) == folder.parent.as_ref());
        let above = above
            .map(|above| format!("{}/", above.name))
            .unwrap_or_default();
        folder
            .name
            .strip_prefix(&above)
            .unwrap_or(&folder.name)
            .to_owned()
    });
    let mut name = use_signal(|| own.unwrap_or_default());
    let mut parent = use_signal(String::new);
    let mut mistake = use_signal(|| None::<String>);
    let new = folder.is_none();
    let mut parents = vec![(String::new(), "No folder".to_owned())];
    if new && kind == Kind::Folder {
        let own = folders.iter().filter(|folder| folder.kind == Kind::Folder);
        parents.extend(own.map(|folder| (folder.id.0.clone(), folder.name.clone())));
    }
    let save = move |()| {
        let wanted = name.read().trim().to_owned();
        if wanted.is_empty() {
            mistake.set(Some(Problem::NoName.to_string()));
            return;
        }
        let (account, folder) = (account.clone(), folder.clone());
        let parent = Some(FolderId(parent())).filter(|parent| !parent.0.is_empty());
        shared.close();
        shared.act("Saved.", async move |ready| {
            let service = ready.hub.mail(&account).await?;
            if let Some(folder) = folder {
                service.rename_folder(&folder.id, &wanted).await
            } else {
                let made = service.create_folder(kind, &wanted, parent.as_ref());
                made.await.map(|_| ())
            }
        });
    };
    rsx! {
        Ask {
            title: if new { "New {what}" } else { "Rename {what}" },
            answer: if new { "Create {what}" } else { "Rename" },
            onanswer: save.clone(),
            TextField {
                label: "Name of the {what}",
                value: name(),
                error: mistake(),
                focus: true,
                oninput: move |text| name.set(text),
                onenter: save,
            }
            if parents.len() > 1 {
                Choice {
                    label: "Inside",
                    options: parents,
                    chosen: parent(),
                    onchange: move |id| parent.set(id),
                }
            }
        }
    }
}

/// Makes a rule for a sender.
#[component]
pub fn NewRule(account: AccountId) -> Element {
    const VERDICTS: [Verdict; 3] = [Verdict::Block, Verdict::Spam, Verdict::Allow];
    let shared = Shared::use_it();
    let mut email = use_signal(String::new);
    let mut verdict = use_signal(|| Verdict::Block);
    let mut mistake = use_signal(|| None::<String>);
    rsx! {
        Ask {
            title: "Add a sender",
            answer: "Add",
            onanswer: move |()| {
                let person = match letter::people(&email.read()) {
                    Ok(people) if people.len() == 1 => people[0].clone(),
                    Ok(_) => return mistake.set(Some("Write one address.".to_owned())),
                    Err(problem) => return mistake.set(Some(problem.to_string())),
                };
                let (account, verdict) = (account.clone(), verdict());
                shared.close();
                shared.act("Saved.", async move |ready| {
                    let service = ready.hub.mail(&account).await?;
                    service.set_sender(&person.email, verdict).await
                });
            },
            TextField {
                label: "Address of the sender",
                kind: "email",
                value: email(),
                error: mistake(),
                focus: true,
                oninput: move |text| email.set(text),
            }
            Choice {
                label: "Mail from them",
                options: VERDICTS.map(|v| (v.name().to_owned(), v.name().to_owned())).to_vec(),
                chosen: verdict().name(),
                onchange: move |name: String| {
                    let found = VERDICTS.into_iter().find(|verdict| verdict.name() == name);
                    verdict.set(found.unwrap_or(Verdict::Block));
                },
            }
        }
    }
}

/// Changes the name and the signature of an address.
#[component]
pub fn EditAddress(account: AccountId, address: Address) -> Element {
    let shared = Shared::use_it();
    let before = html::to_text(&address.signature);
    let mut name = use_signal(|| address.name.clone());
    let mut signature = use_signal(|| before.clone());
    let print = address.fingerprint.clone();
    rsx! {
        Ask {
            title: "{address.email}",
            answer: "Save",
            onanswer: {
                let address = address.clone();
                move |()| {
                    // One that wasn't touched keeps its formatting.
                    let signature = if *signature.read() == before {
                        address.signature.clone()
                    } else {
                        html::from_text(&signature.read())
                    };
                    let (account, id, name) = (account.clone(), address.id.clone(), name());
                    shared.close();
                    shared.act("Saved.", async move |ready| {
                        let service = ready.hub.mail(&account).await?;
                        service.change_address(&id, &name, &signature).await
                    });
                }
            },
            TextField {
                label: "Name that others see",
                value: name(),
                focus: true,
                oninput: move |text| name.set(text),
            }
            div { class: "field",
                label { r#for: "signature", "Signature" }
                textarea {
                    class: "input",
                    id: "signature",
                    rows: 5,
                    "aria-describedby": "signature-hint",
                    initial_value: "{signature.peek()}",
                    oninput: move |event| signature.set(event.value()),
                }
                p { class: "quiet", id: "signature-hint",
                    "Changing it here makes it plain. Use the browser for pictures and formatting."
                }
            }
            if !print.is_empty() {
                p { class: "quiet link", "Fingerprint of its key: {print}" }
            }
        }
    }
}

/// What a filter looks at.
const LOOKS: [(&str, Look); 3] = [
    ("Sender", Look::Sender),
    ("Recipient", Look::Recipient),
    ("Subject", Look::Subject),
];

/// What the user typed for a filter.
#[derive(Clone, Debug, Default, PartialEq)]
struct Typed {
    name: String,
    /// One for each of [`LOOKS`].
    texts: [String; 3],
    any: bool,
    folder: String,
    labels: Vec<String>,
    read: bool,
    star: bool,
}

impl Typed {
    fn filter(&self) -> Result<NewFilter, Problem> {
        let mistake = |text: &str| Err(Problem::Other(text.to_owned()));
        let conditions: Vec<Condition> = LOOKS
            .iter()
            .zip(&self.texts)
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|((_, look), text)| Condition {
                look: *look,
                exactly: false,
                text: text.trim().to_owned(),
            })
            .collect();
        if conditions.is_empty() {
            return mistake("Write what the filter looks for.");
        }
        let then = Then {
            folder: Some(self.folder.clone()).filter(|folder| !folder.is_empty()),
            labels: self.labels.clone(),
            read: self.read,
            star: self.star,
        };
        if then == Then::default() {
            return mistake("Choose what the filter does.");
        }
        let name = match self.name.trim() {
            "" => conditions[0].text.clone(),
            name => name.to_owned(),
        };
        Ok(NewFilter {
            name,
            conditions,
            all: !self.any,
            then,
        })
    }
}

/// Makes a filter.
#[component]
pub fn NewFilterFor(account: AccountId, sender: String, subject: String) -> Element {
    let shared = Shared::use_it();
    // The subject is only a proposal: a filter for both rarely fits again.
    let mut typed = use_signal(|| Typed {
        name: sender.clone(),
        texts: [sender.clone(), String::new(), String::new()],
        ..Typed::default()
    });
    let mut mistake = use_signal(|| None::<String>);
    let folders = shared.folders_of(&account);
    let names = |kind: Kind| -> Vec<String> {
        let own = folders.iter().filter(|folder| folder.kind == kind);
        own.map(|folder| folder.name.clone()).collect()
    };
    let mut places: Vec<(String, String)> = [
        ("", "Leave it where it is"),
        ("archive", "Archive"),
        ("spam", "Spam"),
        ("trash", "Trash"),
    ]
    .map(|(value, words)| (value.to_owned(), words.to_owned()))
    .to_vec();
    places.extend(
        names(Kind::Folder)
            .into_iter()
            .map(|name| (name.clone(), name)),
    );
    let now = typed();
    rsx! {
        Ask {
            title: "New filter",
            answer: "Create filter",
            onanswer: move |()| match typed.read().filter() {
                Ok(filter) => {
                    let account = account.clone();
                    shared.close();
                    shared.act("The filter sorts new mail from now on.", async move |ready| {
                        ready.hub.mail(&account).await?.create_filter(&filter).await
                    });
                }
                Err(problem) => mistake.set(Some(problem.to_string())),
            },
            TextField {
                label: "Name of the filter",
                value: now.name.clone(),
                focus: true,
                oninput: move |text| typed.write().name = text,
            }
            for (at , (name , look)) in LOOKS.into_iter().enumerate() {
                TextField {
                    key: "{name}",
                    label: "{name} contains",
                    value: now.texts[at].clone(),
                    hint: (look == Look::Subject && !subject.is_empty()).then(|| format!("This message: {subject}")),
                    oninput: move |text| typed.write().texts[at] = text,
                }
            }
            Check { label: "One of these is enough", checked: now.any, onchange: move |on| typed.write().any = on }
            Choice {
                label: "Move to",
                options: places,
                chosen: now.folder.clone(),
                onchange: move |folder| typed.write().folder = folder,
            }
            for label in names(Kind::Label) {
                Check {
                    key: "{label}",
                    label: "Add the label {label}",
                    checked: now.labels.contains(&label),
                    onchange: move |on| {
                        let mut typed = typed.write();
                        typed.labels.retain(|one| *one != label);
                        if on {
                            typed.labels.push(label.clone());
                        }
                    },
                }
            }
            Check { label: "Mark as read", checked: now.read, onchange: move |on| typed.write().read = on }
            Check { label: "Star", checked: now.star, onchange: move |on| typed.write().star = on }
            if let Some(mistake) = mistake() {
                p { role: "alert", "{mistake}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_needs_something_to_look_for_and_to_do() {
        let mut typed = Typed::default();
        assert!(typed.filter().is_err());
        typed.texts[2] = " bill ".to_owned();
        assert!(typed.filter().is_err());
        typed.star = true;
        let filter = typed.filter().expect("a filter");
        assert_eq!((&*filter.name, filter.all), ("bill", true));
        assert_eq!(filter.conditions[0].look, Look::Subject);
        assert_eq!(filter.conditions[0].text, "bill");
    }
}
