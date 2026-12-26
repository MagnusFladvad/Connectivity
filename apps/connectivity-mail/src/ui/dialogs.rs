//! The questions the app asks about mails, one at a time. Those about settings
//! are in [`super::settings_dialogs`].

use std::path::PathBuf;

use accounts_client::{AccountId, AccountInfo, Service};
use app_ui::parts::{Button, Check, Choice, Dialog, LinkButton, Look, TextField};
use app_ui::{Platform, use_platform};
use chrono::{Datelike, Days, Local, NaiveTime};
use dioxus::prelude::*;

use super::compose::{Sender, Writing};
use super::reading::{block, change, open_with_program, take_away};
use super::settings_dialogs::{EditAddress, FolderName, NewFilterFor, NewRule};
use super::{Here, Shared, browser, compose, use_loaded};
use crate::services::{Extra, Has, has};
use crate::{
    Address, Backend, Change, FileId, Folder, FolderId, Kind, Mail, Newsletter, NewsletterChange,
    Person, Problem, Role, Where, desk, html,
};

/// What the app asks.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Question {
    Move(Vec<Here>),
    Labels(Vec<Here>),
    Category(Vec<Here>),
    Expire(Vec<Here>),
    DeleteForever(Vec<Here>),
    Snooze(Here),
    Block(Here),
    Phishing(Here),
    /// Use this key, a file of the mail, for the person.
    Trust(Here, Person, FileId),
    Headers(String),
    /// A link in a mail.
    Link(String),
    /// Where a file was saved.
    Saved(PathBuf),
    /// A file by its name, and the picture.
    Picture(String, String),
    /// A file by its name, and where the page finds it.
    Show(String, String),
    /// A file by its name, and what it says.
    Text(String, String),
    /// Attach files, or put pictures in the text if true.
    Attach(bool),
    InsertLink,
    SendLater,
    Options,
    ForgotFile,
    /// Write from another account, although these options get lost.
    ChangeSender(Sender, Vec<&'static str>),
    Discard,
    /// The page where the user unsubscribes.
    Unsubscribe(AccountInfo, Newsletter, String),
    /// Make a folder or label.
    NewFolder(AccountId, Kind),
    RenameFolder(AccountId, Folder),
    DeleteFolder(AccountId, Folder),
    /// Make a filter, with this sender and subject to start with.
    NewFilter(AccountId, String, String),
    NewRule(AccountId),
    EditAddress(AccountId, Address),
}

impl Question {
    /// Asks for a filter that fits a mail.
    pub fn filter_like(here: &Here) -> Self {
        let mail = &here.mail;
        let from = mail.from.email.clone();
        Self::NewFilter(here.account.id.clone(), from, mail.subject.clone())
    }
}

#[component]
pub fn Dialogs(question: Question) -> Element {
    match question {
        Question::Move(items) => rsx! { MoveTo { items, kind: Kind::Folder } },
        Question::Category(items) => rsx! { MoveTo { items, kind: Kind::Category } },
        Question::Labels(items) => rsx! { Labels { items } },
        Question::Expire(items) => rsx! { Expire { items } },
        Question::DeleteForever(items) => rsx! { DeleteForever { items } },
        Question::Snooze(here) => rsx! { Snooze { here } },
        Question::Block(here) => rsx! { Block { here } },
        Question::Phishing(here) => rsx! { Phishing { here } },
        Question::Trust(here, person, key) => rsx! { Trust { here, person, file: key } },
        Question::Headers(text) => rsx! { Words { title: "Headers", text } },
        Question::Text(name, text) => rsx! { Words { title: name, text } },
        Question::Link(address) => rsx! { Link { address } },
        Question::Saved(path) => rsx! { Saved { path } },
        Question::Picture(name, address) | Question::Show(name, address) => {
            rsx! { Show { name, address } }
        }
        Question::Attach(in_text) => rsx! { Attach { in_text } },
        Question::InsertLink => rsx! { InsertLink {} },
        Question::SendLater => rsx! { SendLater {} },
        Question::Options => rsx! { Options {} },
        Question::ForgotFile => rsx! { ForgotFile {} },
        Question::ChangeSender(to, lost) => rsx! { ChangeSender { to, lost } },
        Question::Discard => rsx! { Discard {} },
        Question::Unsubscribe(account, one, page) => rsx! { Unsubscribe { account, one, page } },
        Question::NewFolder(account, kind) => rsx! { FolderName { account, kind } },
        Question::RenameFolder(account, folder) => {
            rsx! { FolderName { account, kind: folder.kind, folder } }
        }
        Question::DeleteFolder(account, folder) => rsx! { DeleteFolder { account, folder } },
        Question::NewFilter(account, sender, subject) => {
            rsx! { NewFilterFor { account, sender, subject } }
        }
        Question::NewRule(account) => rsx! { NewRule { account } },
        Question::EditAddress(account, address) => rsx! { EditAddress { account, address } },
    }
}

/// "The message", or how many.
fn count(items: &[Here]) -> String {
    match items.len() {
        1 => "1 message".to_owned(),
        many => format!("{many} messages"),
    }
}

/// A question with one answer besides "Cancel".
#[component]
pub(super) fn Ask(
    title: String,
    answer: String,
    #[props(default)] danger: bool,
    onanswer: EventHandler<()>,
    children: Element,
) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title,
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
                Button {
                    label: answer,
                    look: if danger { Look::Danger } else { Look::Primary },
                    onclick: move |()| onanswer.call(()),
                }
            },
            {children}
        }
    }
}

/// Moves mails of one account to a folder, or to a category.
#[component]
fn MoveTo(items: Vec<Here>, kind: Kind) -> Element {
    let shared = Shared::use_it();
    let Some(first) = items.first() else {
        return rsx! {};
    };
    let account = first.account.id.clone();
    let folders = shared.folders_of(&account);
    let own = folders.iter().filter(|folder| folder.kind == kind);
    let own = own.map(|folder| (Where::Folder(folder.id.clone()), folder.name.clone()));
    let fixed = Role::ALL.iter().filter(|(role, _)| role.takes_mail());
    let fixed = fixed.map(|(role, name)| (Where::Role(*role), (*name).to_owned()));
    let places: Vec<(Where, String)> = if kind == Kind::Category {
        own.collect()
    } else {
        fixed.chain(own).collect()
    };
    let title = if kind == Kind::Category {
        format!("Move {} to a category", count(&items))
    } else {
        format!("Move {}", count(&items))
    };
    rsx! {
        Dialog {
            title,
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
                if kind == Kind::Folder {
                    Button {
                        label: "New folder",
                        onclick: move |()| shared.ask(Question::NewFolder(account.clone(), Kind::Folder)),
                    }
                }
            },
            if places.is_empty() {
                p { "This account has no categories." }
            }
            div { class: "folders", role: "group", "aria-label": "Places",
                for (place , name) in places {
                    button {
                        key: "{name}",
                        r#type: "button",
                        onclick: {
                            let items = items.clone();
                            move |_| {
                                let done = format!("Moved to {name}.");
                                shared.close();
                                take_away(shared, items.clone(), Change::Move(place.clone()), &done);
                            }
                        },
                        "{name}"
                    }
                }
            }
        }
    }
}

/// Gives mails of one account labels, and takes them away.
#[component]
fn Labels(items: Vec<Here>) -> Element {
    let shared = Shared::use_it();
    let account = items.first().map(|here| here.account.id.clone());
    let Some(account) = account else {
        return rsx! {};
    };
    let labels = shared.folders_of(&account);
    let labels: Vec<Folder> = labels
        .into_iter()
        .filter(|f| f.kind == Kind::Label)
        .collect();
    let has = |id: &FolderId| items.iter().all(|here| here.mail.folders.contains(id));
    let before: Vec<FolderId> = labels
        .iter()
        .map(|l| l.id.clone())
        .filter(|id| has(id))
        .collect();
    let mut chosen = use_signal(|| before.clone());
    rsx! {
        Ask {
            title: "Labels for {count(&items)}",
            answer: "Save",
            onanswer: {
                let labels = labels.clone();
                let account = account.clone();
                move |()| {
                    let now = chosen();
                    let changes: Vec<Change> = labels
                        .iter()
                        .filter(|label| now.contains(&label.id) != before.contains(&label.id))
                        .map(|label| Change::Label(label.id.clone(), now.contains(&label.id)))
                        .collect();
                    let mails: Vec<Mail> = items.iter().map(|here| here.mail.clone()).collect();
                    let account = account.clone();
                    shared.close();
                    shared.act("The labels are saved.", async move |ready| {
                        let service = ready.hub.mail(&account).await?;
                        for change in changes {
                            desk::settle(service.change(&mails, &change).await?)?;
                        }
                        Ok(())
                    });
                }
            },
            if labels.is_empty() {
                p { "This account has no labels yet." }
            }
            for label in labels.clone() {
                Check {
                    key: "{label.id}",
                    label: label.name.clone(),
                    checked: chosen.read().contains(&label.id),
                    onchange: move |on| {
                        let mut chosen = chosen.write();
                        chosen.retain(|id| *id != label.id);
                        if on {
                            chosen.push(label.id.clone());
                        }
                    },
                }
            }
            Button {
                label: "New label",
                onclick: move |()| shared.ask(Question::NewFolder(account.clone(), Kind::Label)),
            }
        }
    }
}

/// Lets mails delete themselves after some days.
#[component]
fn Expire(items: Vec<Here>) -> Element {
    let shared = Shared::use_it();
    let mut days = use_signal(|| "7".to_owned());
    let mut mistake = use_signal(|| None::<String>);
    let on = items.iter().any(|here| here.mail.expires.is_some());
    let stop = items.clone();
    rsx! {
        Ask {
            title: "Delete automatically",
            answer: "Turn on",
            onanswer: move |()| {
                match days.read().trim().parse::<i64>() {
                    Ok(days @ 1..=730) => {
                        let at = Local::now().timestamp() + days * 24 * 60 * 60;
                        shared.close();
                        let done = format!("Deleted automatically in {days} days.");
                        change(shared, items.clone(), Change::Expire(Some(at)), &done);
                    }
                    _ => mistake.set(Some("Write a number of days from 1 to 730.".to_owned())),
                }
            },
            p { "The mail is deleted for good after this time. The service may need a paid plan for it." }
            TextField {
                label: "Days from now",
                value: days(),
                error: mistake(),
                focus: true,
                oninput: move |text| days.set(text),
            }
            if on {
                Button {
                    label: "Keep it instead",
                    onclick: move |()| {
                        shared.close();
                        change(shared, stop.clone(), Change::Expire(None), "It is kept.");
                    },
                }
            }
        }
    }
}

#[component]
fn DeleteForever(items: Vec<Here>) -> Element {
    let shared = Shared::use_it();
    let title = format!("Delete {} forever?", count(&items));
    rsx! {
        Ask {
            title,
            answer: "Delete forever",
            danger: true,
            onanswer: move |()| {
                shared.close();
                take_away(shared, items.clone(), Change::DeleteForever, "Deleted forever.");
            },
            p { "This can't be undone." }
        }
    }
}

/// The times that are offered for later, with words.
fn soon() -> Vec<(String, i64)> {
    let now = Local::now();
    let at = |days: u64, hour: u32| {
        let day = now.date_naive().checked_add_days(Days::new(days))?;
        let time = day.and_time(NaiveTime::from_hms_opt(hour, 0, 0)?);
        let time = time.and_local_timezone(Local).earliest()?;
        Some(time.timestamp()).filter(|time| *time > now.timestamp())
    };
    let to_monday = 7 - u64::from(now.weekday().num_days_from_monday());
    [
        ("Today at 18:00", at(0, 18)),
        ("Tomorrow at 08:00", at(1, 8)),
        ("On Monday at 08:00", at(to_monday, 8)),
    ]
    .into_iter()
    .filter_map(|(words, time)| Some((words.to_owned(), time?)))
    .collect()
}

/// Chooses a time to come: one of a few, or any if the service allows it.
#[component]
fn PickTime(service: Service, ontime: EventHandler<i64>) -> Element {
    let mut day = use_signal(String::new);
    let mut hour = use_signal(|| "08:00".to_owned());
    let mut mistake = use_signal(|| None::<String>);
    rsx! {
        div { class: "buttons",
            for (words , time) in soon() {
                Button { key: "{words}", label: words, onclick: move |()| ontime.call(time) }
            }
        }
        if has(service, Extra::AnyTime).shown() {
            NeedsPlan { service }
            div { class: "pair",
                TextField { label: "Day", kind: "date", value: day(), oninput: move |text| day.set(text) }
                TextField { label: "Time", kind: "time", value: hour(), oninput: move |text| hour.set(text) }
            }
            if let Some(mistake) = mistake() {
                p { role: "alert", "{mistake}" }
            }
            Button {
                label: "Use this day and time",
                onclick: move |()| match desk::later(&format!("{} {}", day(), hour())) {
                    Ok(time) => ontime.call(time),
                    Err(problem) => mistake.set(Some(problem.to_string())),
                },
            }
        }
    }
}

/// Says so if the service wants a paid plan for any time.
#[component]
fn NeedsPlan(service: Service) -> Element {
    rsx! {
        if has(service, Extra::AnyTime) == Has::Paid {
            p { class: "quiet", "For another day or time, {service.name()} needs a paid plan." }
        }
    }
}

#[component]
fn Snooze(here: Here) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title: "Snooze",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
            },
            p { "The conversation leaves the inbox and comes back then." }
            PickTime {
                service: here.account.service,
                ontime: move |time| {
                    let here = here.clone();
                    let done = format!("Snoozed until {}.", app_ui::words::time(time));
                    shared.close();
                    shared.act(&done, async move |ready| {
                        let service = ready.hub.mail(&here.account.id).await?;
                        service.snooze(&here.mail.conversation, Some(time)).await
                    });
                },
            }
        }
    }
}

#[component]
fn SendLater() -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title: "Send later",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
            },
            p { "Until then, the message is in Scheduled." }
            if let Some(writing) = shared.writing.read().as_ref() {
                PickTime {
                    service: writing.account.service,
                    ontime: move |time| compose::send_later(shared, time),
                }
            }
        }
    }
}

#[component]
fn Block(here: Here) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Ask {
            title: "Block {here.mail.from.email}?",
            answer: "Block sender",
            danger: true,
            onanswer: {
                let here = here.clone();
                move |()| {
                    shared.close();
                    block(shared, &here);
                }
            },
            p { "New mail from this address will not arrive. You can undo this in the settings." }
        }
    }
}

#[component]
fn Phishing(here: Here) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Ask {
            title: "Report phishing?",
            answer: "Report",
            danger: true,
            onanswer: move |()| {
                let here = here.clone();
                let mut open = shared.open;
                open.set(None);
                shared.close();
                shared.act("Reported. The mail is in spam.", async move |ready| {
                    let service = ready.hub.mail(&here.account.id).await?;
                    service.report_phishing(&here.mail.id).await
                });
            },
            p { "The service gets the text of this mail to check it, even if it was encrypted. The mail moves to spam." }
        }
    }
}

/// Shows the fingerprint first: that is what the user compares.
#[component]
fn Trust(here: Here, person: Person, file: ReadSignal<FileId>) -> Element {
    let shared = Shared::use_it();
    let from = here.clone();
    let key = use_loaded(move |ready| {
        let (here, file) = (from.clone(), file());
        async move {
            let service = ready.hub.mail(&here.account.id).await?;
            let key = service.file(&here.mail.id, &file).await?;
            let key = String::from_utf8_lossy(&key).into_owned();
            let known = proton_crypto::import_public_key(&key)
                .map_err(|_| Problem::Other("The file is not a public key.".to_owned()))?;
            Ok((key, proton_crypto::fingerprint(&known)))
        }
    });
    let (key, print) = match &*key.read() {
        None => (None, "Loading…".to_owned()),
        Some(Err(problem)) => (None, problem.to_string()),
        Some(Ok((key, print))) => (Some(key.clone()), print.clone()),
    };
    rsx! {
        Ask {
            title: "Trust this key?",
            answer: "Trust key",
            onanswer: {
                let person = person.clone();
                move |()| {
                    let Some(key) = key.clone() else {
                        return;
                    };
                    let (account, person) = (here.account.id.clone(), person.clone());
                    shared.close();
                    shared.act("The key is trusted.", async move |ready| {
                        let service = ready.hub.mail(&account).await?;
                        service.trust_key(&person, &key).await.map(|_| ())
                    });
                }
            },
            p { "Mail to {person} will be encrypted with this key only, and their signature is checked with it." }
            p { "Ask them for the fingerprint of their key in another way than mail, such as on the phone. Trust it only if it is the same:" }
            p { class: "box", role: "status", "{print}" }
        }
    }
}

/// Something to read.
#[component]
fn Words(title: String, text: String) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title,
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button {
                    label: "Copy",
                    onclick: {
                        let text = text.clone();
                        move |()| browser::copy(shared, &text, "Copied.")
                    },
                }
                Button { label: "Close", look: Look::Primary, onclick: move |()| shared.close() }
            },
            pre { class: "words", tabindex: "0", "{text}" }
        }
    }
}

/// Shows where a link really goes, before it opens.
#[component]
fn Link(address: String) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title: "Open this link?",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
                Button {
                    label: "Copy link",
                    onclick: {
                        let address = address.clone();
                        move |()| browser::copy(shared, &address, "The link is copied.")
                    },
                }
                LinkButton {
                    label: "Open link",
                    href: address.clone(),
                    look: Look::Primary,
                    onclick: move |()| shared.close(),
                }
            },
            p { "It goes to:" }
            p { class: "box link", "{address}" }
        }
    }
}

#[component]
fn Saved(path: PathBuf) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title: "Saved",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Close", look: Look::Primary, onclick: move |()| shared.close() }
                Button {
                    label: "Open folder",
                    onclick: {
                        let path = path.clone();
                        move |()| {
                            shared.close();
                            let folder = path.parent().unwrap_or(&path);
                            if let Err(problem) = open_with_program(folder) {
                                shared.fail(problem);
                            }
                        }
                    },
                }
            },
            p { class: "link", "{path.display()}" }
        }
    }
}

#[component]
fn Show(name: String, address: String) -> Element {
    let shared = Shared::use_it();
    let picture = address.starts_with("data:");
    rsx! {
        Dialog {
            title: "{name}",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Close", look: Look::Primary, onclick: move |()| shared.close() }
            },
            div { class: "preview",
                if picture {
                    img { src: address, alt: "{name}" }
                } else {
                    iframe { src: address, title: "{name}" }
                }
            }
        }
    }
}

/// Chooses files for the draft.
#[component]
fn Attach(in_text: bool) -> Element {
    let shared = Shared::use_it();
    let backend = use_context::<Backend>();
    let platform = use_platform();
    let mut about = use_signal(String::new);
    let mut chosen = use_signal(Vec::<PathBuf>::new);
    let mut busy = use_signal(|| false);
    let mut mistake = use_signal(|| None::<String>);
    // A browser's files come through the page's own route instead.
    let pick = move |event: FormEvent| {
        if platform == Platform::Desktop {
            let files = event.files();
            chosen.set(files.iter().map(dioxus::html::FileData::path).collect());
        }
    };
    let add = move |()| {
        if busy() {
            return;
        }
        let backend = backend.clone();
        mistake.set(None);
        busy.set(true);
        spawn(async move {
            let added = async {
                let (folder, paths) = if platform == Platform::Desktop {
                    (None, chosen())
                } else {
                    let (folder, paths) = browser::receive(&backend).await?;
                    (Some(folder), paths)
                };
                let added = if paths.is_empty() {
                    Err(Problem::Other("Choose a file first.".to_owned()))
                } else {
                    let about = in_text.then(|| about.peek().trim().to_owned());
                    compose::attach(shared, paths, about).await
                };
                if let Some(folder) = folder {
                    backend.forget(&folder);
                }
                added
            };
            let added = added.await;
            busy.set(false);
            match added {
                Ok(()) => {
                    shared.close();
                    shared.say("Added.");
                }
                Err(problem) => mistake.set(Some(problem.to_string())),
            }
        });
    };
    rsx! {
        Dialog {
            title: if in_text { "Add an image to the text" } else { "Attach files" },
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
                Button {
                    label: if busy() { "Adding…" } else { "Add" },
                    look: Look::Primary,
                    disabled: busy(),
                    onclick: add,
                }
            },
            div { class: "field",
                label { r#for: "attach-files", if in_text { "Image" } else { "Files" } }
                input {
                    id: "attach-files",
                    r#type: "file",
                    multiple: !in_text,
                    accept: if in_text { "image/png,image/jpeg,image/gif,image/webp" },
                    "data-upload": "true",
                    onchange: pick,
                }
            }
            if in_text {
                TextField {
                    label: "Description",
                    value: about(),
                    hint: "What it shows, for people who can't see it.",
                    oninput: move |text| about.set(text),
                }
            }
            p { class: "quiet", "The files of a mail can be at most 25 MB together." }
            if let Some(mistake) = mistake() {
                p { role: "alert", "{mistake}" }
            }
        }
    }
}

#[component]
fn InsertLink() -> Element {
    let shared = Shared::use_it();
    let mut address = use_signal(|| "https://".to_owned());
    let mut mistake = use_signal(|| None::<String>);
    let insert = move |()| {
        let link = address.read().trim().to_owned();
        let known = ["https://", "http://", "mailto:"];
        let rest = known.iter().find_map(|start| link.strip_prefix(start));
        if rest.is_none_or(str::is_empty) {
            mistake.set(Some(
                "Write a whole address, such as https://example.org.".to_owned(),
            ));
            return;
        }
        shared.close();
        // The focus goes back to the button first.
        dioxus::core::spawn_forever(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            browser::link(&link);
        });
    };
    rsx! {
        Ask { title: "Link", answer: "Add link", onanswer: insert,
            p { "The words you selected become the link. Without a selection, the address itself is written." }
            TextField {
                label: "Address of the page",
                value: address(),
                error: mistake(),
                focus: true,
                oninput: move |text| address.set(text),
                onenter: insert,
            }
        }
    }
}

/// How many seconds a mail lives, as the choices say it.
const LIVES: [(&str, &str); 6] = [
    ("", "Never"),
    ("3600", "1 hour"),
    ("86400", "1 day"),
    ("604800", "7 days"),
    ("1209600", "14 days"),
    ("2419200", "28 days"),
];

/// Everything that can be chosen for the open draft.
#[component]
fn Options() -> Element {
    let shared = Shared::use_it();
    let start = use_hook(|| shared.writing.peek().clone());
    let password = start.as_ref().and_then(|w| w.sending.password.clone());
    let (secret, clue) = password.unwrap_or_default();
    let mut secret = use_signal(|| secret);
    let mut clue = use_signal(|| clue);
    let mut mistake = use_signal(|| None::<String>);
    let Some(writing) = (shared.writing)() else {
        return rsx! {};
    };
    let shown = |extra: Extra| has(writing.account.service, extra).shown();
    let life = writing.sending.expires_in;
    let life = life.map(|life| life.to_string()).unwrap_or_default();
    let set = |how: fn(&mut Writing, bool)| {
        move |on: bool| compose::change(shared, |writing| how(writing, on))
    };
    let done = move |()| {
        let (secret, clue) = (secret(), clue());
        if !secret.is_empty() && secret.chars().count() < 8 {
            mistake.set(Some("Use at least 8 characters.".to_owned()));
            return;
        }
        let password = (!secret.is_empty()).then_some((secret, clue));
        compose::change(shared, |writing| writing.sending.password = password);
        shared.close();
    };
    rsx! {
        Dialog {
            title: "Options for this message",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Done", look: Look::Primary, onclick: done }
            },
            Check {
                label: "Plain text, without formatting",
                checked: !writing.draft.html,
                onchange: move |plain: bool| compose::change_format(shared, !plain),
            }
            Check {
                label: "Text runs from right to left",
                checked: writing.draft.right_to_left,
                onchange: set(|writing, on| writing.draft.right_to_left = on),
            }
            if shown(Extra::AskReceipt) {
                Check {
                    label: "Ask for a read receipt",
                    checked: writing.draft.ask_receipt,
                    onchange: set(|writing, on| writing.draft.ask_receipt = on),
                }
            }
            if shown(Extra::Keys) {
                Check {
                    label: "Attach my public key",
                    checked: writing.draft.attach_key,
                    onchange: set(|writing, on| writing.draft.attach_key = on),
                }
            }
            if shown(Extra::SendExpiring) {
                Choice {
                    label: "Delete after",
                    options: LIVES.map(|(value, words)| (value.to_owned(), words.to_owned())).to_vec(),
                    chosen: life,
                    onchange: move |life: String| {
                        compose::change(shared, |writing| writing.sending.expires_in = life.parse().ok());
                    },
                }
            }
            if shown(Extra::ReaderPassword) {
                TextField {
                    label: "Password for readers of other services",
                    kind: "password",
                    value: secret(),
                    error: mistake(),
                    hint: "They get a link and open the message with it. Tell them the password in another way. Leave it empty for none.",
                    oninput: move |text| secret.set(text),
                }
                TextField {
                    label: "Hint for the password",
                    value: clue(),
                    hint: "Everyone who gets the link can read it.",
                    oninput: move |text| clue.set(text),
                }
            }
        }
    }
}

/// Asks before a draft loses options that the other account's service lacks.
#[component]
fn ChangeSender(to: Sender, lost: Vec<&'static str>) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Ask {
            title: "Change account?",
            answer: "Change account",
            onanswer: {
                let to = to.clone();
                move |()| {
                    shared.close();
                    compose::change_sender(shared, to.clone());
                }
            },
            p { "{to.account.title()} does not have everything this message uses. This is left out if you change:" }
            ul {
                for one in lost {
                    li { key: "{one}", "{one}" }
                }
            }
        }
    }
}

#[component]
fn ForgotFile() -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title: "Send without a file?",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
                Button { label: "Attach file", onclick: move |()| shared.ask(Question::Attach(false)) }
                Button { label: "Send without file", look: Look::Primary, onclick: move |()| compose::send(shared) }
            },
            p { "Your message speaks of a file, but none is attached." }
        }
    }
}

#[component]
fn Discard() -> Element {
    let shared = Shared::use_it();
    rsx! {
        Ask {
            title: "Discard this draft?",
            answer: "Discard draft",
            danger: true,
            onanswer: move |()| compose::discard(shared),
            p { "It is deleted for good. This can't be undone." }
        }
    }
}

/// Unsubscribing on a page of the sender: only the user knows if it worked.
#[component]
fn Unsubscribe(account: AccountInfo, one: Newsletter, page: String) -> Element {
    let shared = Shared::use_it();
    rsx! {
        Dialog {
            title: "Unsubscribe from {one.name}",
            onclose: move |()| shared.close(),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| shared.close() }
                Button {
                    label: "I have unsubscribed",
                    onclick: move |()| {
                        let (account, id) = (account.id.clone(), one.id.clone());
                        shared.close();
                        shared.act("Unsubscribed.", async move |ready| {
                            let service = ready.hub.mail(&account).await?;
                            let change = NewsletterChange::Unsubscribed;
                            service.change_newsletter(&id, &change).await.map(|_| ())
                        });
                    },
                }
                LinkButton { label: "Open the page", href: page.clone(), look: Look::Primary }
            },
            p { "This newsletter lets you unsubscribe only on its own page:" }
            p { class: "box link", "{page}" }
        }
    }
}

#[component]
fn DeleteFolder(account: AccountId, folder: Folder) -> Element {
    let shared = Shared::use_it();
    let what = if folder.kind == Kind::Label {
        "label"
    } else {
        "folder"
    };
    rsx! {
        Ask {
            title: "Delete the {what} {folder.name}?",
            answer: "Delete {what}",
            danger: true,
            onanswer: move |()| {
                let (account, id) = (account.clone(), folder.id.clone());
                shared.close();
                shared.act("Deleted.", async move |ready| {
                    ready.hub.mail(&account).await?.delete_folder(&id).await
                });
            },
            p { "Its messages are kept and stay in All mail." }
        }
    }
}

/// The text of HTML in the other format.
pub(super) fn converted(text: &str, to_html: bool) -> String {
    if to_html {
        html::from_text(text)
    } else {
        html::to_text(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offered_times_are_to_come() {
        let now = Local::now().timestamp();
        let all = soon();
        assert!(all.len() >= 2);
        assert!(
            all.iter()
                .all(|(_, time)| *time > now && *time < now + 8 * 86_400)
        );
    }
}
