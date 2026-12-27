//! An open mail and everything that can be done with it (sketches mail-1 and
//! mail-4).

use accounts_client::AccountId;
use app_ui::parts::{Button, Icon, LinkButton, Look, Menu, MenuEntry, Picture};
use app_ui::web::encoded;
use app_ui::{Platform, use_platform, words};
use dioxus::prelude::*;

use super::dialogs::Question;
use super::{Here, Page, Shared, browser, compose, listing, use_loaded};
use crate::desk::{self, Pictures};
use crate::html::Cleaned;
use crate::services::{Extra, has};
use crate::{
    Answer, Change, MailFile, OpenMail, Problem, Ready, Role, Setting, Text, Unsubscribing,
    Verdict, Where, mcp,
};

/// The largest file that is shown as text.
const LARGEST_TEXT: usize = 1_000_000;

/// What is known of the mail that is open.
#[derive(Clone, Debug, PartialEq)]
struct Opened {
    mail: OpenMail,
    /// The pictures it brings itself.
    pictures: Pictures,
    /// What the user set for the account, as far as it matters here.
    remote: bool,
    confirm_links: bool,
}

async fn open(ready: Ready, shared: Shared, here: Here) -> Result<Opened, Problem> {
    let service = ready.hub.mail(&here.account.id).await?;
    let (mail, settings) = futures_util::join!(service.read(&here.mail.id), service.settings());
    let mail = mail?;
    // Without them, everything that should ask does.
    let settings: Vec<Setting> = settings.unwrap_or_default();
    let mut pictures = Pictures::new();
    if desk::is_on(&settings, "embedded-pictures") {
        let missing = desk::shown(&mail, &pictures).missing;
        pictures = desk::own_pictures(&*service, &mail.mail.id, &mail.files, &missing).await;
    }
    if mail.mail.unread {
        let read = service.change(std::slice::from_ref(&mail.mail), &Change::Read(true));
        // Not worth a message: it's tried again the next time.
        match read.await.and_then(desk::settle) {
            Ok(()) => shared.refresh(),
            Err(problem) => tracing::debug!(%problem, "can't mark a mail as read"),
        }
    }
    let confirm = settings.iter().find(|one| one.id == "confirm-links");
    Ok(Opened {
        remote: desk::is_on(&settings, "remote-pictures"),
        confirm_links: confirm.is_none_or(Setting::is_on),
        mail,
        pictures,
    })
}

/// Groups mails by account, for one call to each.
pub(super) fn by_account(items: &[Here]) -> Vec<(AccountId, Vec<crate::Mail>)> {
    let mut groups: Vec<(AccountId, Vec<crate::Mail>)> = Vec::new();
    for here in items {
        let mail = here.mail.clone();
        match groups.iter_mut().find(|(id, _)| *id == here.account.id) {
            Some((_, mails)) => mails.push(mail),
            None => groups.push((here.account.id.clone(), vec![mail])),
        }
    }
    groups
}

/// Changes mails of any accounts.
pub(super) fn change(shared: Shared, mails: Vec<Here>, change: Change, done: &str) {
    shared.act(done, async move |ready| {
        let mut each = crate::Each::new();
        for (account, mails) in by_account(&mails) {
            let service = ready.hub.mail(&account).await?;
            each.extend(service.change(&mails, &change).await?);
        }
        desk::settle(each)
    });
}

/// Changes mails so that they leave the list, and opens the next one.
pub(super) fn take_away(mut shared: Shared, mails: Vec<Here>, how: Change, done: &str) {
    let gone = |here: &Here| mails.iter().any(|one| one.key() == here.key());
    let next = {
        let listed = shared.listed.peek();
        let open = shared.open.peek().clone();
        match open.filter(|open| gone(open)) {
            Some(open) => {
                let at = listed.iter().position(|here| here.key() == open.key());
                let after = listed.iter().skip(at.unwrap_or(0));
                Some(
                    after
                        .filter(|here| !gone(here))
                        .find(|here| !here.mail.is_draft())
                        .cloned(),
                )
            }
            None => None,
        }
    };
    if let Some(next) = next {
        shared.open.set(next);
    }
    shared.picked.set(Vec::new());
    change(shared, mails, how, done);
}

/// Moves mails to the trash, or asks before deleting them for good if they are
/// there.
fn delete(shared: Shared, mails: Vec<Here>) {
    let in_trash = |here: &Here| here.mail.is_in(Role::Trash) || here.mail.is_in(Role::Spam);
    if !mails.is_empty() && mails.iter().all(in_trash) {
        shared.ask(Question::DeleteForever(mails));
    } else {
        let to = Change::Move(Where::Role(Role::Trash));
        take_away(shared, mails, to, "Moved to the trash.");
    }
}

#[component]
pub fn Reading(here: Here) -> Element {
    let shared = Shared::use_it();
    let mut opened = use_signal(|| None::<Result<Opened, Problem>>);
    // Read once: a refresh of the list doesn't load it all again.
    use_future({
        let here = here.clone();
        move || {
            let here = here.clone();
            async move {
                let Some(ready) = shared.ready.peek().clone() else {
                    return;
                };
                opened.set(Some(open(ready, shared, here).await));
            }
        }
    });
    let answer = opened.read().clone();
    match answer {
        None => rsx! {
            p { class: "empty", role: "status", "Loading…" }
        },
        Some(Err(problem)) => rsx! {
            div { class: "page", role: "alert",
                h2 { "Can't open this message" }
                p { "{problem}" }
            }
        },
        Some(Ok(opened)) => rsx! { Whole { here, opened } },
    }
}

/// The mail with its actions.
#[component]
fn Whole(here: Here, opened: Opened) -> Element {
    let mail = opened.mail.clone();
    let about = &here.mail;
    let to: Vec<String> = mail.mail.to.iter().map(ToString::to_string).collect();
    let cc: Vec<String> = mail.mail.cc.iter().map(ToString::to_string).collect();
    let subject = match mail.mail.subject.trim() {
        "" => "No subject",
        subject => subject,
    };
    rsx! {
        article { class: "page mail",
            Buttons { here: here.clone(), mail: mail.clone() }
            div { class: "heading",
                h2 { "{subject}" }
                span { class: "badge account", "{here.account.title()}" }
            }
            div {
                p { strong { "{mail.mail.from}" } }
                p { class: "quiet", "To {to.join(\", \")}. {words::time(mail.mail.time)}" }
                if !cc.is_empty() {
                    p { class: "quiet", "Cc {cc.join(\", \")}" }
                }
                p { class: "quiet safety",
                    Picture { icon: Icon::Lock }
                    "{mail.protection()}"
                }
            }
            Notices { here: here.clone(), mail: mail.clone() }
            Body { here: here.clone(), opened }
            for file in mail.files.clone() {
                File { key: "{file.id}", here: here.clone(), file }
            }
            if let Some(time) = about.expires {
                p { class: "box", "This message is deleted automatically on {words::time(time)}." }
            }
            Around { here }
            if let Text::Locked(_) = mail.text {
                p { class: "quiet", "Open it in the browser to see whether it works there." }
            }
        }
    }
}

/// The row of buttons, and the menu with the rest.
#[component]
fn Buttons(here: Here, mail: OpenMail) -> Element {
    let shared = Shared::use_it();
    let about = here.mail.clone();
    let one = || vec![here.clone()];
    let answer = |how: Answer| {
        let here = here.clone();
        move |()| compose::start_answer(shared, here.clone(), how)
    };
    let move_to = |role: Role, done: &'static str| {
        let here = here.clone();
        move |()| {
            let to = Change::Move(Where::Role(role));
            take_away(shared, vec![here.clone()], to, done);
        }
    };
    let ask = |question: Question| move |()| shared.ask(question.clone());
    // Only what the account's service has.
    let extra = |label: &'static str, extra: Extra, question: Question| {
        let has = has(here.account.service, extra);
        rsx! {
            if has.shown() {
                MenuEntry { label, badge: has.badge(), onclick: ask(question) }
            }
        }
    };
    let web = use_platform() == Platform::Web;
    let key = encoded(&here.key());
    let starred = about.is_in(Role::Starred);
    let person = mail.mail.from.clone();
    rsx! {
        div { class: "buttons",
            Button { label: "Reply", look: Look::Primary, onclick: answer(Answer::Reply) }
            Button { label: "Reply all", onclick: answer(Answer::ReplyAll) }
            Button { label: "Forward", onclick: answer(Answer::Forward) }
            if about.is_in(Role::Archive) || about.is_in(Role::Trash) {
                Button { label: "Move to inbox", onclick: move_to(Role::Inbox, "Moved to the inbox.") }
            } else {
                Button { label: "Archive", onclick: move_to(Role::Archive, "Archived.") }
            }
            Button { label: "Move", onclick: ask(Question::Move(one())) }
            Button {
                label: "Delete",
                look: Look::Danger,
                onclick: {
                    let here = here.clone();
                    move |()| delete(shared, vec![here.clone()])
                },
            }
            Menu { label: "More actions",
                MenuEntry {
                    label: "Mark as unread",
                    onclick: {
                        let here = here.clone();
                        move |()| {
                            let mut open = shared.open;
                            open.set(None);
                            change(shared, vec![here.clone()], Change::Read(false), "Marked as unread.");
                        }
                    },
                }
                MenuEntry {
                    label: if starred { "Remove star" } else { "Star" },
                    onclick: {
                        let here = here.clone();
                        move |()| {
                            let done = if starred { "The star is gone." } else { "Starred." };
                            change(shared, vec![here.clone()], Change::Star(!starred), done);
                        }
                    },
                }
                if about.snoozed.is_some() {
                    MenuEntry {
                        label: "Back to the inbox now",
                        onclick: {
                            let here = here.clone();
                            move |()| {
                                let here = here.clone();
                                shared.act("Back in the inbox.", async move |ready| {
                                    let service = ready.hub.mail(&here.account.id).await?;
                                    service.snooze(&here.mail.conversation, None).await
                                });
                            }
                        },
                    }
                } else {
                    {extra("Snooze", Extra::Snooze, Question::Snooze(here.clone()))}
                }
                {extra("Labels", Extra::Labels, Question::Labels(one()))}
                {extra("Move to category", Extra::Categories, Question::Category(one()))}
                {extra("Delete automatically", Extra::DeleteAutomatically, Question::Expire(one()))}
                if about.is_in(Role::Spam) {
                    MenuEntry { label: "Not spam", onclick: move_to(Role::Inbox, "Moved to the inbox.") }
                } else {
                    MenuEntry { label: "Move to spam", onclick: move_to(Role::Spam, "Moved to spam.") }
                }
                if !about.own {
                    {extra("Block sender", Extra::SenderRules, Question::Block(here.clone()))}
                    {extra("Report phishing", Extra::ReportPhishing, Question::Phishing(here.clone()))}
                    if has(here.account.service, Extra::Contacts).shown() {
                        MenuEntry {
                            label: "Save sender to contacts",
                            onclick: {
                                let here = here.clone();
                                move |()| {
                                    let (account, person) = (here.account.id.clone(), person.clone());
                                    shared.act("Saved to contacts.", async move |ready| {
                                        ready.hub.mail(&account).await?.save_contact(&person).await
                                    });
                                }
                            },
                        }
                    }
                    {extra("Filter messages like this", Extra::Filters, Question::filter_like(&here))}
                }
                MenuEntry { label: "Print", onclick: move |()| browser::print() }
                MenuEntry { label: "View headers", onclick: ask(Question::Headers(mail.header.clone())) }
                if web {
                    MenuEntry { label: "Download headers", href: "/mail?mail={key}&headers=1" }
                    MenuEntry { label: "Download message", href: "/mail?mail={key}" }
                } else {
                    MenuEntry { label: "Download headers", onclick: save(shared, here.clone(), mail.clone(), true) }
                    MenuEntry { label: "Download message", onclick: save(shared, here.clone(), mail.clone(), false) }
                }
                if about.is_in(Role::Trash) || about.is_in(Role::Spam) {
                    MenuEntry { label: "Delete forever", danger: true, onclick: ask(Question::DeleteForever(one())) }
                }
            }
        }
    }
}

/// Saves the mail, or its headers, in the user's folder for downloads.
fn save(shared: Shared, here: Here, mail: OpenMail, headers: bool) -> impl FnMut(()) + Clone {
    move |()| {
        let (here, mail) = (here.clone(), mail.clone());
        shared.act("", async move |ready| {
            let path = if headers {
                let name = desk::file_name(&mail, "txt");
                desk::save(&desk::downloads(), &name, mail.header.as_bytes()).await?
            } else {
                let service = ready.hub.mail(&here.account.id).await?;
                let whole = service.whole(&here.mail.id).await?;
                let name = desk::file_name(&mail, "eml");
                desk::save(&desk::downloads(), &name, whole.as_bytes()).await?
            };
            shared.ask(Question::Saved(path));
            Ok(())
        });
    }
}

/// What the user should know or answer before reading.
#[component]
fn Notices(here: Here, mail: OpenMail) -> Element {
    let shared = Shared::use_it();
    let mut answered = use_signal(Vec::<&'static str>::new);
    let act = move |what: &'static str, done: &'static str, here: Here| {
        answered.write().push(what);
        shared.act(done, async move |ready| {
            let service = ready.hub.mail(&here.account.id).await?;
            let id = &here.mail.id;
            match what {
                "receipt" => service.send_receipt(id).await,
                "list" => service.unsubscribe(id).await,
                _ => {
                    service.mark_safe(id).await?;
                    if here.mail.is_in(Role::Spam) {
                        let to = Change::Move(Where::Role(Role::Inbox));
                        desk::settle(
                            service
                                .change(std::slice::from_ref(&here.mail), &to)
                                .await?,
                        )?;
                    }
                    Ok(())
                }
            }
        });
    };
    let open = |what: &str| !answered.read().contains(&what);
    let key = mail.files.iter().find(|file| mcp::is_key(file)).cloned();
    let event = mail.files.iter().any(|file| {
        file.media_type == "text/calendar" || file.name.to_lowercase().ends_with(".ics")
    });
    let page = shared
        .ready
        .peek()
        .as_ref()
        .and_then(|ready| ready.hub.web_page(&here.account.id, &here.mail));
    rsx! {
        if let Some(warning) = mail.mail.warning.filter(|_| open("safe")) {
            div { class: "box notice", role: "note",
                p { "{warning.text()}" }
                Button {
                    label: "Not spam",
                    onclick: {
                        let here = here.clone();
                        let mut act = act;
                        move |()| act("safe", "Marked as safe.", here.clone())
                    },
                }
            }
        }
        if let Some(how) = mail.unsubscribing.clone().filter(|_| open("list")) {
            div { class: "box notice", role: "note",
                p { "This is a mailing list." }
                match how {
                    Unsubscribing::Direct => rsx! {
                        Button {
                            label: "Unsubscribe",
                            onclick: {
                                let here = here.clone();
                                let mut act = act;
                                move |()| act("list", "Unsubscribed.", here.clone())
                            },
                        }
                    },
                    Unsubscribing::Page(page) => rsx! {
                        LinkButton { label: "Unsubscribe in the browser", href: page }
                    },
                }
            }
        }
        if event {
            div { class: "box notice", role: "note",
                p { "This message has an invitation. Answer it in the browser." }
                if let Some(page) = page {
                    LinkButton { label: "Answer in the browser", href: page }
                }
            }
        }
        if mail.wants_receipt && open("receipt") {
            div { class: "box notice", role: "note",
                p { "The sender asks for a read receipt." }
                Button {
                    label: "Send receipt",
                    onclick: {
                        let here = here.clone();
                        let mut act = act;
                        move |()| act("receipt", "The receipt is sent.", here.clone())
                    },
                }
            }
        }
        if let Some(key) = key.filter(|_| !here.mail.own && has(here.account.service, Extra::Keys).shown()) {
            div { class: "box notice", role: "note",
                p { "The sender attached an encryption key. Use it for them from now on?" }
                Button {
                    label: "Trust key",
                    onclick: {
                        let (here, person) = (here.clone(), mail.mail.from.clone());
                        move |()| shared.ask(Question::Trust(here.clone(), person.clone(), key.id.clone()))
                    },
                }
            }
        }
    }
}

/// The text, cleaned, with only the pictures that may be shown.
#[component]
fn Body(here: Here, opened: Opened) -> Element {
    let shared = Shared::use_it();
    let mut remote = use_signal(Pictures::new);
    let mut loading = use_signal(|| false);
    let mut tried = use_signal(|| false);
    let shown: Cleaned = {
        let mut pictures = opened.pictures.clone();
        pictures.extend(remote.read().clone());
        desk::shown(&opened.mail, &pictures)
    };
    let load = {
        let (account, blocked) = (here.account.id.clone(), shown.blocked.clone());
        move |()| {
            let (account, blocked) = (account.clone(), blocked.clone());
            loading.set(true);
            spawn(async move {
                let ready = shared.ready.peek().clone();
                if let Some(ready) = ready {
                    match ready.hub.mail(&account).await {
                        Ok(service) => {
                            let found = desk::remote_pictures(&*service, &blocked).await;
                            remote.write().extend(found);
                        }
                        Err(problem) => shared.fail(problem),
                    }
                }
                tried.set(true);
                loading.set(false);
            });
        }
    };
    use_hook({
        let mut load = load.clone();
        let wanted = opened.remote && !shown.blocked.is_empty();
        move || {
            if wanted {
                load(());
            }
        }
    });
    let id = "mail-body";
    use_future(move || async move {
        if opened.confirm_links {
            browser::catch_links(id, |address| shared.ask(Question::Link(address))).await;
        }
    });
    let trackers = match shown.trackers {
        0 => String::new(),
        1 => "1 tracker blocked.".to_owned(),
        many => format!("{many} trackers blocked."),
    };
    rsx! {
        if !shown.blocked.is_empty() {
            div { class: "box notice", role: "note",
                if tried() {
                    p { "{shown.blocked.len()} images could not be loaded." }
                } else {
                    p { "Remote images are blocked. {trackers}" }
                }
                Button {
                    label: if loading() { "Loading…" } else if tried() { "Try again" } else { "Load images" },
                    disabled: loading(),
                    onclick: load,
                }
            }
        }
        if shown.blocked.is_empty() && !trackers.is_empty() {
            p { class: "quiet", "{trackers}" }
        }
        if let Text::Locked(why) = &opened.mail.text {
            div { class: "box", role: "alert", p { "{why}" } }
        } else {
            // Mails are made for a light page.
            div {
                class: "text",
                id,
                dir: if opened.mail.right_to_left { "rtl" } else { "auto" },
                dangerous_inner_html: "{shown.html}",
            }
        }
    }
}

/// A file with what can be done with it.
#[component]
fn File(here: Here, file: MailFile) -> Element {
    let shared = Shared::use_it();
    let web = use_platform() == Platform::Web;
    let address = format!(
        "/file?mail={}&file={}",
        encoded(&here.key()),
        encoded(&file.id.0)
    );
    let get = {
        let (here, file) = (here.clone(), file.clone());
        move |show: bool| {
            let (here, file) = (here.clone(), file.clone());
            let address = address.clone();
            shared.act("", async move |ready| {
                let service = ready.hub.mail(&here.account.id).await?;
                let content = service.file(&here.mail.id, &file.id).await?;
                if !show {
                    let path = desk::save(&desk::downloads(), &file.name, &content).await?;
                    shared.ask(Question::Saved(path));
                    return Ok(());
                }
                let text = std::str::from_utf8(&content).ok();
                let text = text.filter(|text| text.len() <= LARGEST_TEXT && !text.contains('\0'));
                if let Some(picture) = crate::html::data_address(&content) {
                    shared.ask(Question::Picture(file.name.clone(), picture));
                } else if crate::web::showable(&content).is_some() && web {
                    shared.ask(Question::Show(
                        file.name.clone(),
                        format!("{address}&show=1"),
                    ));
                } else if let Some(text) = text {
                    shared.ask(Question::Text(file.name.clone(), text.to_owned()));
                } else if web {
                    return Err(Problem::Other(
                        "This kind of file can't be shown here. Download it instead.".to_owned(),
                    ));
                } else {
                    let path = ready.copy_to_open(&file.name, &content).await?;
                    open_with_program(&path)?;
                }
                Ok(())
            });
        }
    };
    let size = words::size(file.size);
    rsx! {
        div { class: "box notice", role: "group", "aria-label": "File {file.name}",
            Picture { icon: Icon::File }
            p { "{file.name}, {size}" }
            Button {
                label: "Preview",
                onclick: {
                    let get = get.clone();
                    move |()| get(true)
                },
            }
            if web {
                a {
                    class: "button",
                    href: "/file?mail={encoded(&here.key())}&file={encoded(&file.id.0)}",
                    download: "{file.name}",
                    "Download"
                }
            } else {
                Button { label: "Download", onclick: move |()| get(false) }
            }
        }
    }
}

/// Opens a file with the program that the desktop has for it.
pub(super) fn open_with_program(path: &std::path::Path) -> Result<(), Problem> {
    let mut child = std::process::Command::new("xdg-open")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The rest of the conversation, and the way to the next mail.
#[component]
fn Around(here: Here) -> Element {
    let shared = Shared::use_it();
    let mut unfolded = use_signal(|| false);
    let rest = use_loaded({
        let here = here.clone();
        move |ready| {
            let here = here.clone();
            async move {
                let service = ready.hub.mail(&here.account.id).await?;
                let mut mails = service.conversation(&here.mail.conversation).await?;
                mails.retain(|mail| mail.id != here.mail.id);
                Ok(mails)
            }
        }
    });
    let rest: Vec<Here> = match &*rest.read() {
        Some(Ok(mails)) => mails
            .iter()
            .map(|mail| Here {
                account: here.account.clone(),
                mail: mail.clone(),
            })
            .collect(),
        _ => Vec::new(),
    };
    let listed = shared.listed.read().clone();
    let at = listed.iter().position(|one| one.key() == here.key());
    let before = at
        .and_then(|at| at.checked_sub(1))
        .and_then(|at| listed.get(at))
        .cloned();
    let next = at.and_then(|at| listed.get(at + 1)).cloned();
    rsx! {
        if !rest.is_empty() {
            section { "aria-label": "Conversation",
                Button {
                    label: match rest.len() {
                        1 => "1 other message in this conversation".to_owned(),
                        many => format!("{many} other messages in this conversation"),
                    },
                    look: Look::Bare,
                    icon: if unfolded() { Icon::Down } else { Icon::Next },
                    onclick: move |()| unfolded.toggle(),
                }
                if unfolded() {
                    ul { class: "rest",
                        for one in rest {
                            li { key: "{one.key()}",
                                button {
                                    class: "row",
                                    r#type: "button",
                                    onclick: {
                                        let one = one.clone();
                                        move |_| listing::open(shared, &one)
                                    },
                                    span { "{one.mail.from.shown()}" }
                                    span { class: "quiet", "{words::time(one.mail.time)}" }
                                }
                            }
                        }
                    }
                }
            }
        }
        div { class: "buttons",
            if let Some(before) = before {
                Button { label: "Previous message", onclick: move |()| listing::open(shared, &before) }
            }
            if let Some(next) = next {
                Button { label: "Next message", onclick: move |()| listing::open(shared, &next) }
            }
        }
    }
}

/// What can be done with several mails at once.
#[component]
pub fn Several(picked: Vec<Here>, page: Page) -> Element {
    let mut shared = Shared::use_it();
    let accounts = by_account(&picked).len();
    let count = picked.len();
    let title = match count {
        1 => "1 message selected".to_owned(),
        many => format!("{many} messages selected"),
    };
    let mark = |read: bool, done: &'static str| {
        let picked = picked.clone();
        move |()| change(shared, picked.clone(), Change::Read(read), done)
    };
    let star = {
        let picked = picked.clone();
        move |()| change(shared, picked.clone(), Change::Star(true), "Starred.")
    };
    let move_to = |role: Role, done: &'static str| {
        let picked = picked.clone();
        move |()| {
            take_away(
                shared,
                picked.clone(),
                Change::Move(Where::Role(role)),
                done,
            );
        }
    };
    let ask = |question: Question| move |()| shared.ask(question.clone());
    let labels = picked
        .iter()
        .all(|here| has(here.account.service, Extra::Labels).shown());
    let all_drafts = picked.iter().all(|here| here.mail.is_draft());
    rsx! {
        div { class: "page",
            h2 { role: "status", "{title}" }
            div { class: "buttons",
                Button { label: "Mark as read", onclick: mark(true, "Marked as read.") }
                Button { label: "Mark as unread", onclick: mark(false, "Marked as unread.") }
                Button { label: "Star", onclick: star }
                Button { label: "Archive", onclick: move_to(Role::Archive, "Archived.") }
                Button { label: "Move to inbox", onclick: move_to(Role::Inbox, "Moved to the inbox.") }
                Button { label: "Move to spam", onclick: move_to(Role::Spam, "Moved to spam.") }
                if accounts == 1 {
                    Button { label: "Move", onclick: ask(Question::Move(picked.clone())) }
                    if labels {
                        Button { label: "Labels", onclick: ask(Question::Labels(picked.clone())) }
                    }
                }
                Button {
                    label: "Delete",
                    look: Look::Danger,
                    onclick: {
                        let picked = picked.clone();
                        move |()| delete(shared, picked.clone())
                    },
                }
                if page.deletes_for_good() || all_drafts {
                    Button {
                        label: "Delete forever",
                        look: Look::Danger,
                        onclick: ask(Question::DeleteForever(picked.clone())),
                    }
                }
                Button { label: "Select none", onclick: move |()| shared.picked.set(Vec::new()) }
            }
            if accounts > 1 {
                p { class: "box",
                    "Mail from different accounts is selected, so only actions that all of them have are shown."
                }
            }
        }
    }
}

/// Decides about a sender.
pub(super) fn block(shared: Shared, here: &Here) {
    let (account, email) = (here.account.id.clone(), here.mail.from.email.clone());
    shared.act("The sender is blocked.", async move |ready| {
        let service = ready.hub.mail(&account).await?;
        service.set_sender(&email, Verdict::Block).await
    });
}
