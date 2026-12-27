//! Writing and sending (sketches mail-2 and mail-4).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use accounts_client::{AccountInfo, Service};
use app_ui::parts::{Button, Icon, Look, Menu, MenuEntry, Picture, TextField};
use app_ui::words;
use dioxus::prelude::*;

use super::dialogs::Question;
use super::{Here, JustSent, Page, Shared, browser, use_loaded};
use crate::desk::{self, Pictures};
use crate::services::{self, Extra};
use crate::{
    Address, Answer, Contact, Draft, MailFile, MailId, NewFile, Origin, Person, Problem,
    Protection, Ready, SavedDraft, Sending, html, letter,
};

/// How long the user must have stopped before a draft is saved by itself.
const SAVE_AFTER: i64 = 4;
/// How many suggestions a field shows.
const SUGGESTIONS: usize = 5;

/// A draft that is open.
#[derive(Clone, Debug)]
pub struct Writing {
    /// Tells it from others that were open.
    pub number: u64,
    /// The account it goes from.
    pub account: AccountInfo,
    /// Which mail it is at the service, once it was saved.
    pub id: Option<MailId>,
    /// The mail it answers, until it is saved for the first time.
    pub origin: Option<Origin>,
    /// What it says. The people are in the fields below, as they are typed.
    pub draft: Draft,
    /// The mail before, which goes under the text.
    pub quote: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub files: Vec<MailFile>,
    /// The pictures in the text, by the mail's own name for them.
    pub pictures: Pictures,
    pub sending: Sending,
    /// When it was changed last, if that isn't saved yet (Unix time).
    pub changed: Option<i64>,
    /// When it was saved last (Unix time).
    pub saved: Option<i64>,
}

fn now() -> i64 {
    chrono::Local::now().timestamp()
}

/// A number that no draft had before.
fn number() -> u64 {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    NUMBER.fetch_add(1, Ordering::Relaxed)
}

impl Writing {
    fn new(account: AccountInfo, mut draft: Draft, origin: Option<Origin>) -> Self {
        let quote = if draft.html {
            let (own, quote) = letter::split_quote(&draft.text);
            let (own, quote) = (own.to_owned(), quote.to_owned());
            draft.text = own;
            quote
        } else {
            String::new()
        };
        Self {
            number: number(),
            account,
            id: None,
            origin,
            to: letter::typed(&draft.to),
            cc: letter::typed(&draft.cc),
            bcc: letter::typed(&draft.bcc),
            draft,
            quote,
            files: Vec::new(),
            pictures: Pictures::new(),
            sending: Sending::default(),
            changed: None,
            saved: None,
        }
    }

    /// What to call it.
    pub fn title(&self) -> String {
        match self.draft.subject.trim() {
            "" => "New message".to_owned(),
            subject => subject.to_owned(),
        }
    }

    /// The whole mail. Fails if someone typed isn't an address.
    pub fn whole(&self) -> Result<Draft, Problem> {
        Ok(Draft {
            to: letter::people(&self.to)?,
            cc: letter::people(&self.cc)?,
            bcc: letter::people(&self.bcc)?,
            text: format!("{}{}", self.draft.text, self.quote),
            ..self.draft.clone()
        })
    }

    /// The whole mail while it isn't finished: without what is only half an
    /// address.
    fn so_far(&self) -> Draft {
        let people = |typed: &str| -> Vec<Person> {
            letter::people(typed).unwrap_or_else(|_| {
                let parts = typed.split([',', ';']);
                let parts = parts.filter_map(|part| letter::people(part).ok());
                parts.flatten().collect()
            })
        };
        Draft {
            to: people(&self.to),
            cc: people(&self.cc),
            bcc: people(&self.bcc),
            text: format!("{}{}", self.draft.text, self.quote),
            ..self.draft.clone()
        }
    }

    /// Takes over what the editor holds. Pictures get the mail's own names
    /// again, and whatever was pasted is cleaned.
    fn take(&mut self, html: &str) {
        let mut text = html.to_owned();
        let mut names = Pictures::new();
        for (name, shown) in &self.pictures {
            text = text.replace(shown, name);
            names.insert(name.clone(), name.clone());
        }
        let text = html::clean(&text, &names).html;
        if text != self.draft.text {
            self.draft.text = text;
            self.changed = Some(now());
        }
    }
}

/// Changes the draft that is open, and notes that it isn't saved.
pub(super) fn change(mut shared: Shared, how: impl FnOnce(&mut Writing)) {
    if let Some(writing) = shared.writing.write().as_mut() {
        how(writing);
        writing.changed = Some(now());
    }
}

/// Saves a draft at its service.
async fn save(ready: &Ready, writing: &Writing) -> Result<SavedDraft, Problem> {
    let service = ready.hub.mail(&writing.account.id).await?;
    let origin = writing.origin.as_ref().filter(|_| writing.id.is_none());
    service
        .save_draft(writing.id.as_ref(), &writing.so_far(), origin)
        .await
}

/// Saves the draft that is open. Returns which mail it is.
pub(super) async fn save_open(mut shared: Shared) -> Result<MailId, Problem> {
    // One at a time, or a new draft would be saved as two.
    static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _alone = ALONE.lock().await;
    let ready = shared.ready.peek().clone().ok_or(Problem::Gone)?;
    let writing = shared.writing.peek().clone().ok_or(Problem::Gone)?;
    if let (Some(id), None) = (&writing.id, writing.changed) {
        return Ok(id.clone());
    }
    let saved = save(&ready, &writing).await?;
    if let Some(open) = shared.writing.write().as_mut()
        && open.number == writing.number
    {
        open.id = Some(saved.id.clone());
        open.origin = None;
        open.files = saved.files;
        open.saved = Some(now());
        // What was typed meanwhile is still to be saved.
        if open.changed == writing.changed {
            open.changed = None;
        }
    }
    Ok(saved.id)
}

/// Puts the open draft aside for another. It's saved if it has to be.
fn put_aside(mut shared: Shared) {
    let Some(before) = shared.writing.write().take() else {
        return;
    };
    if before.changed.is_none() {
        return;
    }
    shared.act("The draft is saved.", async move |ready| {
        save(&ready, &before).await.map(|_| ())
    });
}

/// Starts a new mail, from the account that the page is about.
pub(super) fn start_new(shared: Shared, to: Option<Person>) {
    let Some(account) = shared.account_here() else {
        return;
    };
    put_aside(shared);
    shared.act("", async move |ready| {
        let service = ready.hub.mail(&account.id).await?;
        let mut draft = desk::new_draft(&*service, None, None).await?;
        draft.to.extend(to);
        shared.write(Writing::new(account, draft, None));
        Ok(())
    });
}

/// Starts an answer to a mail.
pub(super) fn start_answer(shared: Shared, here: Here, how: Answer) {
    put_aside(shared);
    shared.act("", async move |ready| {
        let service = ready.hub.mail(&here.account.id).await?;
        let (draft, origin) = desk::answer(&*service, &here.mail.id, how, None).await?;
        let files = service.read(&here.mail.id).await?.files;
        let mut writing = Writing::new(here.account, draft, Some(origin.clone()));
        writing.files = files;
        writing.files.retain(|file| origin.files.contains(&file.id));
        shared.write(writing);
        Ok(())
    });
}

/// Opens a draft to go on writing.
pub(super) fn open_draft(shared: Shared, here: Here) {
    let is_open = shared
        .writing
        .peek()
        .as_ref()
        .is_some_and(|open| open.id.as_ref() == Some(&here.mail.id));
    if is_open {
        shared.go(Page::Write);
        return;
    }
    put_aside(shared);
    shared.act("", async move |ready| {
        let service = ready.hub.mail(&here.account.id).await?;
        let (draft, files) = service.open_draft(&here.mail.id).await?;
        let mut writing = Writing::new(here.account, draft, None);
        let shown = html::clean(&writing.draft.text, &Pictures::new());
        writing.pictures =
            desk::own_pictures(&*service, &here.mail.id, &files, &shown.missing).await;
        // The editor shows only what it holds itself.
        let remote = desk::remote_pictures(&*service, &shown.blocked).await;
        writing.pictures.extend(remote);
        writing.id = Some(here.mail.id);
        writing.files = files;
        shared.write(writing);
        Ok(())
    });
}

/// Takes over the text as it is in the editor now.
async fn take_text(mut shared: Shared) {
    let html = shared
        .writing
        .peek()
        .as_ref()
        .is_some_and(|writing| writing.draft.html);
    if html
        && let Some(content) = browser::editor_content().await
        && let Some(writing) = shared.writing.write().as_mut()
    {
        writing.take(&content);
    }
}

/// Checks the mail, and sends it if there is nothing to ask.
fn check_and_send(shared: Shared, at: Option<i64>) {
    dioxus::core::spawn_forever(async move {
        take_text(shared).await;
        let Some(writing) = shared.writing.peek().clone() else {
            return;
        };
        let draft = match writing.whole() {
            Ok(draft) => draft,
            Err(problem) => return shared.fail(problem),
        };
        if draft.everyone().next().is_none() {
            return shared.fail(Problem::NoRecipient);
        }
        // A picture in the text is no file that the user speaks of.
        let with_file = writing.files.iter().any(|file| file.content_id.is_none());
        change(shared, |writing| writing.sending.at = at);
        if !with_file && letter::speaks_of_a_file(&draft) {
            shared.ask(Question::ForgotFile);
        } else {
            send(shared);
        }
    });
}

/// Sends the open draft. If it fails, the draft is there again.
pub(super) fn send(mut shared: Shared) {
    let Some(ready) = shared.ready.peek().clone() else {
        return;
    };
    shared.close();
    dioxus::core::spawn_forever(async move {
        let sent = async {
            let whole = {
                let writing = shared.writing.peek();
                writing.as_ref().ok_or(Problem::Gone)?.whole()?
            };
            let id = save_open(shared).await?;
            let writing = shared.writing.write().take().ok_or(Problem::Gone)?;
            shared.back();
            let service = match ready.hub.mail(&writing.account.id).await {
                Ok(service) => service,
                Err(problem) => return Err((problem, Some(writing)).into()),
            };
            match service.send(&id, &whole, &writing.sending).await {
                Ok(sent) => Ok((writing, sent)),
                Err(problem) => Err(Failed(problem, Some(Box::new(writing)))),
            }
        };
        match sent.await {
            Ok((writing, sent)) => {
                let later = writing.sending.at.is_some();
                shared.sent.set(Some(JustSent {
                    account: writing.account,
                    mail: sent.id.clone(),
                    undo: later || sent.undo_seconds > 0,
                    later,
                }));
                shared.refresh();
                if !later {
                    let wait = u64::from(sent.undo_seconds);
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    if let Some(just) = shared.sent.write().as_mut()
                        && just.mail == sent.id
                    {
                        just.undo = false;
                    }
                }
            }
            Err(Failed(problem, kept)) => {
                if let Some(kept) = kept
                    && shared.writing.peek().is_none()
                {
                    shared.write(*kept);
                }
                shared.fail(format!("The message was not sent. {problem}"));
            }
        }
    });
}

/// Why a mail wasn't sent, and the draft if it was closed already.
struct Failed(Problem, Option<Box<Writing>>);

impl From<Problem> for Failed {
    fn from(problem: Problem) -> Self {
        Self(problem, None)
    }
}

impl From<(Problem, Option<Writing>)> for Failed {
    fn from((problem, writing): (Problem, Option<Writing>)) -> Self {
        Self(problem, writing.map(Box::new))
    }
}

/// Deletes the open draft.
pub(super) fn discard(mut shared: Shared) {
    shared.close();
    let Some(writing) = shared.writing.write().take() else {
        return;
    };
    shared.back();
    shared.act("The draft is deleted.", async move |ready| {
        match writing.id {
            Some(id) => {
                let service = ready.hub.mail(&writing.account.id).await?;
                service.discard_draft(&id).await
            }
            None => Ok(()),
        }
    });
}

/// Saves the draft and closes it.
fn close(mut shared: Shared) {
    dioxus::core::spawn_forever(async move {
        take_text(shared).await;
        let changed = shared
            .writing
            .peek()
            .as_ref()
            .is_some_and(|writing| writing.changed.is_some());
        if changed && let Err(problem) = save_open(shared).await {
            return shared.fail(format!("The draft is not saved. {problem}"));
        }
        shared.writing.set(None);
        shared.back();
        shared.refresh();
    });
}

/// Adds files to the open draft, or pictures to its text with this description.
pub(super) async fn attach(
    mut shared: Shared,
    paths: Vec<PathBuf>,
    in_text: Option<String>,
) -> Result<(), Problem> {
    let id = save_open(shared).await?;
    let ready = shared.ready.peek().clone().ok_or(Problem::Gone)?;
    let account = shared.writing.peek().as_ref().map(|w| w.account.clone());
    let account = account.ok_or(Problem::Gone)?;
    let largest = services::largest_files(account.service);
    let service = ready.hub.mail(&account.id).await?;
    for path in paths {
        let mut file: NewFile = desk::local_file(&path, largest).await?;
        let mut picture = None;
        if in_text.is_some() {
            let shown = html::data_address(&file.content).ok_or_else(|| {
                Problem::Other(format!("{} is no picture that mails can show.", file.name))
            })?;
            let name = format!("{:032x}@connectivity", rand::random::<u128>());
            file.content_id = Some(name.clone());
            picture = Some((format!("cid:{name}"), shown));
        }
        let added = service.add_file(&id, file).await?;
        if let Some(writing) = shared.writing.write().as_mut()
            && writing.id.as_ref() == Some(&id)
        {
            writing.files.push(added);
            if let Some((name, shown)) = picture {
                let about = html::from_text(in_text.as_deref().unwrap_or_default());
                let image = format!("<img src=\"{shown}\" alt=\"{about}\">");
                browser::format("insertHTML", Some(&image));
                writing.pictures.insert(name, shown);
            }
        }
    }
    Ok(())
}

/// Takes a file out of the open draft.
fn detach(mut shared: Shared, file: MailFile) {
    shared.act("The file is removed.", async move |ready| {
        let id = save_open(shared).await?;
        let account = shared.writing.peek().as_ref().map(|w| w.account.id.clone());
        let service = ready.hub.mail(&account.ok_or(Problem::Gone)?).await?;
        // Saving may have given the files of a forwarded mail new IDs.
        let files = shared.writing.peek().as_ref().map(|w| w.files.clone());
        let files = files.unwrap_or_default();
        let known = files.iter().find(|one| one.id == file.id);
        let known = known.or_else(|| files.iter().find(|one| one.name == file.name));
        let gone = known.ok_or(Problem::Gone)?.id.clone();
        service.remove_file(&id, &gone).await?;
        if let Some(writing) = shared.writing.write().as_mut() {
            writing.files.retain(|one| one.id != gone);
        }
        Ok(())
    });
}

/// The address that a draft goes from next, and the one before.
#[derive(Clone, Debug, PartialEq)]
pub struct Sender {
    pub account: AccountInfo,
    pub address: Address,
    pub old: Option<Address>,
}

/// An option of a draft that not every service has: what it is, its name,
/// whether the draft uses it, and how to leave it out.
type OneOption = (Extra, &'static str, fn(&Writing) -> bool, fn(&mut Writing));

const OPTIONS: [OneOption; 4] = [
    (
        Extra::ReaderPassword,
        "Password for other readers",
        |writing| writing.sending.password.is_some(),
        |writing| writing.sending.password = None,
    ),
    (
        Extra::SendExpiring,
        "Delete after a time",
        |writing| writing.sending.expires_in.is_some(),
        |writing| writing.sending.expires_in = None,
    ),
    (
        Extra::AskReceipt,
        "Read receipt",
        |writing| writing.draft.ask_receipt,
        |writing| writing.draft.ask_receipt = false,
    ),
    (
        Extra::Keys,
        "My public key",
        |writing| writing.draft.attach_key,
        |writing| writing.draft.attach_key = false,
    ),
];

/// What a draft uses that `has` says is missing.
fn missing(writing: &Writing, has: impl Fn(Extra) -> bool) -> Vec<&'static OneOption> {
    let options = OPTIONS.iter();
    options
        .filter(|(extra, _, uses, _)| uses(writing) && !has(*extra))
        .collect()
}

/// The names of what a draft uses and the service doesn't have.
fn lost(writing: &Writing, service: Service) -> Vec<&'static str> {
    let missing = missing(writing, |extra| services::has(service, extra).shown());
    missing.into_iter().map(|(_, name, ..)| *name).collect()
}

/// Takes out of a draft what `has` says is missing.
fn leave_out(writing: &mut Writing, has: impl Fn(Extra) -> bool) {
    for (_, _, _, leave) in missing(writing, has) {
        leave(writing);
    }
}

/// Lets the mail go from another address, also of another account.
pub(super) fn change_sender(mut shared: Shared, change: Sender) {
    let Sender {
        account,
        address,
        old,
    } = change;
    dioxus::core::spawn_forever(async move {
        take_text(shared).await;
        let Some(mut writing) = shared.writing.peek().clone() else {
            return;
        };
        // The signature goes with the address, if it is still as it was.
        if let Some(old) = old {
            for (before, after) in [
                (&old.signature, &address.signature),
                (&old.footer, &address.footer),
            ] {
                let none = Pictures::new();
                let before = html::clean(before, &none).html;
                if !before.trim().is_empty() && writing.draft.html {
                    let after = html::clean(after, &none).html;
                    writing.draft.text = writing.draft.text.replace(&before, &after);
                }
            }
        }
        writing.draft.from = address.id;
        if writing.account.id == account.id {
            // A new number brings the text into the editor again.
            writing.number = number();
            writing.changed = Some(now());
            shared.writing.set(Some(writing));
            return;
        }
        let service = account.service;
        shared.act("", async move |ready| {
            let mut moved = Writing::new(account, writing.so_far(), None);
            moved.to.clone_from(&writing.to);
            moved.cc.clone_from(&writing.cc);
            moved.bcc.clone_from(&writing.bcc);
            moved.pictures.clone_from(&writing.pictures);
            moved.sending = writing.sending.clone();
            leave_out(&mut moved, |extra| services::has(service, extra).shown());
            moved.changed = Some(now());
            move_files(&ready, &writing, &mut moved).await?;
            shared.writing.set(Some(moved));
            Ok(())
        });
    });
}

/// Brings the files of a draft to another account, and deletes the draft that
/// is left behind.
async fn move_files(ready: &Ready, from: &Writing, to: &mut Writing) -> Result<(), Problem> {
    let old = ready.hub.mail(&from.account.id).await?;
    // The files of an answer that wasn't saved yet are in the mail it answers.
    let origin = from.origin.as_ref().map(|origin| &origin.mail);
    if let Some(holder) = from.id.as_ref().or(origin)
        && !from.files.is_empty()
    {
        let new = ready.hub.mail(&to.account.id).await?;
        let saved = new.save_draft(None, &to.so_far(), None).await?;
        for file in &from.files {
            let file = NewFile {
                name: file.name.clone(),
                media_type: file.media_type.clone(),
                content_id: file.content_id.clone(),
                content: old.file(holder, &file.id).await?,
            };
            to.files.push(new.add_file(&saved.id, file).await?);
        }
        to.id = Some(saved.id);
    }
    if let Some(id) = &from.id {
        old.discard_draft(id).await?;
    }
    Ok(())
}

#[component]
pub fn Compose() -> Element {
    let mut shared = Shared::use_it();
    let start = use_hook(|| shared.writing.peek().clone());
    let Some(start) = start else {
        return rsx! {};
    };
    use_future(move || async move {
        browser::follow_editor(|html| {
            if let Some(writing) = shared.writing.write().as_mut() {
                writing.take(&html);
            }
        })
        .await;
    });
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let changed = shared.writing.peek().as_ref().and_then(|w| w.changed);
            if changed.is_some_and(|at| now() - at >= SAVE_AFTER)
                && let Err(problem) = save_open(shared).await
            {
                shared.fail(format!("The draft is not saved. {problem}"));
                // Not again at once: the next change tries again.
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        }
    });
    // Leaving the page saves too.
    use_drop(move || {
        let changed = shared.writing.peek().as_ref().and_then(|w| w.changed);
        if changed.is_some() {
            dioxus::core::spawn_forever(async move {
                if let Err(problem) = save_open(shared).await {
                    shared.fail(format!("The draft is not saved. {problem}"));
                }
            });
        }
    });
    let Some(writing) = (shared.writing)() else {
        return rsx! {};
    };
    let shown = use_hook(|| html::clean(&start.draft.text, &start.pictures).html);
    let direction = if writing.draft.right_to_left {
        "rtl"
    } else {
        "ltr"
    };
    let saved = writing.saved.map(|at| {
        format!(
            "Draft saved {} in {}",
            words::time(at),
            writing.account.title()
        )
    });
    rsx! {
        div { class: "page compose",
            div { class: "heading",
                h2 { "{writing.title()}" }
                Button {
                    label: "Minimize",
                    hint: "Keeps the draft open at the side",
                    onclick: move |()| {
                        spawn(async move {
                            take_text(shared).await;
                            shared.back();
                        });
                    },
                }
                Button { label: "Close", onclick: move |()| close(shared) }
            }
            FromAddress { writing_account: writing.account.clone(), from: writing.draft.from.0.clone() }
            People { writing_account: writing.account.clone(), to: writing.to.clone(), cc: writing.cc.clone(), bcc: writing.bcc.clone() }
            TextField {
                label: "Subject",
                value: writing.draft.subject.clone(),
                oninput: move |text| change(shared, |writing| writing.draft.subject = text),
            }
            if writing.draft.html {
                Format {}
                div {
                    class: "input editor",
                    id: browser::EDITOR,
                    contenteditable: "true",
                    role: "textbox",
                    "aria-multiline": "true",
                    "aria-label": "Message text",
                    dir: direction,
                    dangerous_inner_html: "{shown}",
                }
            } else {
                div { class: "field",
                    label { r#for: "plain-text", "Message text" }
                    textarea {
                        class: "input editor",
                        id: "plain-text",
                        dir: direction,
                        initial_value: "{start.draft.text}",
                        oninput: move |event| change(shared, |writing| writing.draft.text = event.value()),
                    }
                }
            }
            if !writing.quote.is_empty() {
                div { class: "box notice",
                    p { "The message before is included below your text." }
                    Button {
                        label: "Leave it out",
                        onclick: move |()| change(shared, |writing| writing.quote.clear()),
                    }
                }
            }
            for file in writing.files.clone() {
                div { key: "{file.id}", class: "box notice", role: "group", "aria-label": "File {file.name}",
                    Picture { icon: Icon::File }
                    p { "{file.name}, {words::size(file.size)}" }
                    Button {
                        label: "Remove",
                        onclick: {
                            let file = file.clone();
                            move |()| detach(shared, file.clone())
                        },
                    }
                }
            }
            Protections { writing_account: writing.account.clone(), to: writing.to.clone(), cc: writing.cc.clone(), bcc: writing.bcc.clone(), password: writing.sending.password.is_some() }
            div { class: "buttons",
                Button { label: "Send", look: Look::Primary, onclick: move |()| check_and_send(shared, None) }
                if services::has(writing.account.service, Extra::SendLater).shown() {
                    Button { label: "Send later", onclick: move |()| shared.ask(Question::SendLater) }
                }
                Button { label: "Attach file", onclick: move |()| shared.ask(Question::Attach(false)) }
                Button { label: "Options", onclick: move |()| shared.ask(Question::Options) }
                Button {
                    label: "Save draft",
                    onclick: move |()| {
                        spawn(async move {
                            take_text(shared).await;
                            match save_open(shared).await {
                                Ok(_) => shared.say("The draft is saved."),
                                Err(problem) => shared.fail(format!("The draft is not saved. {problem}")),
                            }
                        });
                    },
                }
                Button { label: "Discard draft", look: Look::Danger, onclick: move |()| shared.ask(Question::Discard) }
            }
            if let Some(saved) = saved {
                p { class: "quiet", "{saved}" }
            }
        }
    }
}

/// Writes with formatting from now on, or without.
pub(super) fn change_format(mut shared: Shared, to_html: bool) {
    dioxus::core::spawn_forever(async move {
        take_text(shared).await;
        let Some(mut writing) = shared.writing.peek().clone() else {
            return;
        };
        if writing.draft.html == to_html {
            return;
        }
        let own = writing.draft.text.clone();
        writing.draft.text = super::dialogs::converted(&own, to_html);
        writing.quote = super::dialogs::converted(&writing.quote, to_html);
        writing.draft.html = to_html;
        writing.changed = Some(now());
        // A new number shows the text in the other kind of field.
        writing.number = number();
        shared.writing.set(Some(writing));
    });
}

/// Schedules the open draft.
pub(super) fn send_later(shared: Shared, at: i64) {
    shared.close();
    check_and_send(shared, Some(at));
}

/// How the list of senders writes an address of an account.
fn sender(account: &AccountInfo, address: &Address, several: bool) -> String {
    if !several {
        address.email.clone()
    } else if account.name.eq_ignore_ascii_case(&address.email) {
        account.title()
    } else {
        format!("{}, {}", address.email, account.title())
    }
}

/// The address the mail goes from.
#[component]
fn FromAddress(writing_account: AccountInfo, from: String) -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    let own = use_loaded(move |ready| {
        let accounts = shared.accounts.read().clone();
        async move {
            let mut all: Vec<(AccountInfo, Address)> = Vec::new();
            for account in accounts {
                // An account that doesn't answer can't send either.
                let Ok(service) = ready.hub.mail(&account.id).await else {
                    continue;
                };
                let own = service.addresses().await.unwrap_or_default().into_iter();
                let own = own.filter(|address| address.can_send);
                all.extend(own.map(|address| (account.clone(), address)));
            }
            Ok(all)
        }
    });
    let own = match &*own.read() {
        Some(Ok(own)) => own.clone(),
        _ => Vec::new(),
    };
    let several = accounts.len() > 1;
    let value = |account: &AccountInfo, address: &Address| format!("{}/{}", account.id, address.id);
    let now = format!("{}/{from}", writing_account.id);
    let old = own
        .iter()
        .find(|(account, address)| value(account, address) == now);
    let old = old.map(|(_, address)| address.clone());
    rsx! {
        div { class: "field",
            label { r#for: "from", "From" }
            select {
                class: "input",
                id: "from",
                onchange: {
                    let own = own.clone();
                    move |event: FormEvent| {
                        let mut own = own.iter();
                        let chosen = own.find(|(account, address)| value(account, address) == event.value());
                        if let Some((account, address)) = chosen.cloned() {
                            let lost = shared.writing.peek().as_ref().map(|w| lost(w, account.service));
                            let change = Sender { account, address, old: old.clone() };
                            match lost {
                                Some(lost) if !lost.is_empty() => {
                                    shared.ask(Question::ChangeSender(change, lost));
                                }
                                _ => change_sender(shared, change),
                            }
                        }
                    }
                },
                if own.is_empty() {
                    option { "{writing_account.title()}" }
                }
                for (account , address) in own.clone() {
                    option {
                        key: "{value(&account, &address)}",
                        value: "{value(&account, &address)}",
                        selected: value(&account, &address) == now,
                        "{sender(&account, &address, several)}"
                    }
                }
            }
        }
    }
}

/// Everyone in the groups and contacts that fits what is typed last.
fn suggested(contacts: &[Contact], typed: &str) -> Vec<(String, Vec<Person>)> {
    let last = typed.rsplit([',', ';']).next().unwrap_or_default();
    let last = last.trim().to_lowercase();
    if last.chars().count() < 2 || last.contains('>') {
        return Vec::new();
    }
    let mut groups: Vec<&String> = contacts.iter().flat_map(|one| &one.groups).collect();
    groups.sort_unstable();
    groups.dedup();
    let groups = groups.into_iter().filter(|name| {
        let name = name.to_lowercase();
        name.contains(&last)
            || last
                .strip_prefix("group: ")
                .is_some_and(|l| name.contains(l))
    });
    let groups = groups.map(|name| {
        let members = contacts.iter().filter(|one| one.groups.contains(name));
        let members = members.map(|one| one.person.clone()).collect();
        (format!("Group: {name}"), members)
    });
    let people = contacts
        .iter()
        .filter(|one| {
            let known = one.person.to_string().to_lowercase();
            known.contains(&last) && one.person.email.to_lowercase() != last
        })
        .map(|one| (one.person.to_string(), vec![one.person.clone()]));
    groups.chain(people).take(SUGGESTIONS).collect()
}

/// What is typed, with these people instead of the last part.
fn completed(typed: &str, people: &[Person]) -> String {
    let before = typed.rfind([',', ';']).map_or("", |at| &typed[..at]);
    let people = letter::typed(people);
    if before.trim().is_empty() {
        format!("{people}, ")
    } else {
        format!("{}, {people}, ", before.trim())
    }
}

/// The fields for the recipients, with suggestions.
#[component]
fn People(
    writing_account: ReadSignal<AccountInfo>,
    to: String,
    cc: String,
    bcc: String,
) -> Element {
    let shared = Shared::use_it();
    let contacts = use_resource(move || {
        let (ready, account) = (
            shared.ready.peek().clone(),
            writing_account.read().id.clone(),
        );
        async move {
            let service = ready?.hub.mail(&account).await.ok()?;
            service.contacts().await.ok()
        }
    });
    let contacts = contacts.read().clone().flatten().unwrap_or_default();
    let field = |label: &'static str, value: String, set: fn(&mut Writing, String)| {
        let suggestions = suggested(&contacts, &value);
        let typed = value.clone();
        rsx! {
            div { class: "stack",
                TextField {
                    label,
                    value,
                    oninput: move |text| change(shared, |writing| set(writing, text)),
                }
                if !suggestions.is_empty() {
                    ul { class: "suggestions", "aria-label": "Suggestions for {label}",
                        for (name , people) in suggestions {
                            li { key: "{name}",
                                button {
                                    class: "row",
                                    r#type: "button",
                                    onclick: {
                                        let typed = typed.clone();
                                        move |_| {
                                            let all = completed(&typed, &people);
                                            change(shared, |writing| set(writing, all));
                                        }
                                    },
                                    "{name}"
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    rsx! {
        {field("To", to, |writing, text| writing.to = text)}
        div { class: "pair",
            {field("Cc", cc, |writing, text| writing.cc = text)}
            {field("Bcc", bcc, |writing, text| writing.bcc = text)}
        }
    }
}

/// Says who will be able to read the mail on its way.
#[component]
fn Protections(
    writing_account: ReadSignal<AccountInfo>,
    to: ReadSignal<String>,
    cc: ReadSignal<String>,
    bcc: ReadSignal<String>,
    password: ReadSignal<bool>,
) -> Element {
    let shared = Shared::use_it();
    // Asked once for each address, however often the text changes.
    let mut known = use_signal(HashMap::<(String, bool), Protection>::new);
    let found = use_resource(move || {
        let typed = [to(), cc(), bcc()].join(",");
        let (account, password) = (writing_account.read().id.clone(), password());
        let ready = shared.ready.peek().clone();
        async move {
            // The user may still be typing.
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let service = ready?.hub.mail(&account).await.ok()?;
            let people = letter::people(&typed).unwrap_or_default();
            let mut all = Vec::new();
            for person in people {
                let key = (person.email.to_lowercase(), password);
                let before = known.peek().get(&key).copied();
                let protection = match before {
                    Some(before) => Ok(before),
                    None => service.protection(&person.email, password).await,
                };
                if let Ok(protection) = protection {
                    known.write().insert(key, protection);
                }
                all.push((person.email, protection));
            }
            Some(all)
        }
    });
    let found = found.read().clone().flatten().unwrap_or_default();
    if found.is_empty() {
        return rsx! {};
    }
    let words = |protection: &Result<Protection, Problem>| match protection {
        Ok(protection) => protection.text().to_owned(),
        Err(problem) => problem.to_string(),
    };
    rsx! {
        ul { class: "box", "aria-label": "Protection",
            for (email , protection) in found {
                li { key: "{email}", "{email}: {words(&protection)}" }
            }
        }
    }
}

/// The buttons that change how the text looks.
#[component]
fn Format() -> Element {
    let shared = Shared::use_it();
    let button = |label: &'static str, command: &'static str, value: Option<&'static str>| {
        rsx! {
            Button { label, onclick: move |()| browser::format(command, value) }
        }
    };
    let entry = |label: &'static str, command: &'static str, value: &'static str| {
        rsx! {
            MenuEntry { label, onclick: move |()| browser::format(command, Some(value)) }
        }
    };
    rsx! {
        div { class: "buttons format", role: "toolbar", "aria-label": "Format",
            Menu { label: "Font",
                {entry("Sans serif", "fontName", "Arial, sans-serif")}
                {entry("Serif", "fontName", "Georgia, serif")}
                {entry("Fixed width", "fontName", "Courier New, monospace")}
            }
            Menu { label: "Size",
                {entry("Small", "fontSize", "2")}
                {entry("Normal", "fontSize", "3")}
                {entry("Large", "fontSize", "5")}
                {entry("Very large", "fontSize", "6")}
            }
            Menu { label: "Text color",
                {entry("Black", "foreColor", "#000000")}
                {entry("Gray", "foreColor", "#595959")}
                {entry("Red", "foreColor", "#a3231b")}
                {entry("Green", "foreColor", "#1c6b34")}
                {entry("Blue", "foreColor", "#1a56a8")}
            }
            {button("Bold", "bold", None)}
            {button("Italic", "italic", None)}
            {button("Underline", "underline", None)}
            {button("Strikethrough", "strikeThrough", None)}
            {button("Bullet list", "insertUnorderedList", None)}
            {button("Numbered list", "insertOrderedList", None)}
            Menu { label: "Align",
                MenuEntry { label: "Left", onclick: move |()| browser::format("justifyLeft", None) }
                MenuEntry { label: "Center", onclick: move |()| browser::format("justifyCenter", None) }
                MenuEntry { label: "Right", onclick: move |()| browser::format("justifyRight", None) }
            }
            {button("Quote", "formatBlock", Some("blockquote"))}
            Button { label: "Link", onclick: move |()| shared.ask(Question::InsertLink) }
            Button { label: "Image", onclick: move |()| shared.ask(Question::Attach(true)) }
            {button("Clear formatting", "removeFormat", None)}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::account;

    fn contact(name: &str, group: &str) -> Contact {
        Contact {
            person: Person {
                name: name.to_owned(),
                email: format!("{}@example.org", name.to_lowercase()),
            },
            groups: vec![group.to_owned()],
        }
    }

    #[test]
    fn what_another_service_lacks_is_named_and_left_out() {
        let mut writing = Writing::new(account("a"), Draft::default(), None);
        writing.sending.password = Some(("secret123".to_owned(), String::new()));
        writing.draft.ask_receipt = true;
        let has = |extra| extra == Extra::AskReceipt;
        let names: Vec<&str> = missing(&writing, has).iter().map(|one| one.1).collect();
        assert_eq!(names, ["Password for other readers"]);
        leave_out(&mut writing, has);
        assert!(writing.sending.password.is_none() && writing.draft.ask_receipt);
        assert!(missing(&writing, has).is_empty());
    }

    #[test]
    fn a_sender_shows_the_address_and_the_service() {
        let mut from = account("work");
        let address = crate::testing::address("work");
        assert_eq!(sender(&from, &address, false), "work@example.org");
        assert_eq!(
            sender(&from, &address, true),
            "work@example.org, work (Proton)"
        );
        from.name.clone_from(&from.email);
        assert_eq!(sender(&from, &address, true), "work@example.org (Proton)");
    }

    #[test]
    fn contacts_and_groups_are_suggested() {
        let all = [
            contact("Ada", "Team"),
            contact("Bo", "Team"),
            contact("Cy", "Home"),
        ];
        let names = |typed| -> Vec<String> {
            suggested(&all, typed)
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        };
        assert_eq!(names("bo@example.org, ad"), ["Ada <ada@example.org>"]);
        assert_eq!(names("a"), Vec::<String>::new());
        assert_eq!(names("team"), ["Group: Team"]);
        assert_eq!(names("ada@example.org"), Vec::<String>::new());
        let (_, team) = suggested(&all, "x@example.org; tea").remove(0);
        assert_eq!(
            completed("x@example.org; tea", &team),
            "x@example.org, Ada <ada@example.org>, Bo <bo@example.org>, "
        );
        assert_eq!(completed("ad", &team[..1]), "Ada <ada@example.org>, ");
    }

    #[test]
    fn what_is_typed_in_the_editor_is_cleaned_and_keeps_its_pictures() {
        let draft = Draft {
            html: true,
            text: "<div>x</div><div class=\"mail_quote\">before</div>".to_owned(),
            ..Draft::default()
        };
        let mut writing = Writing::new(account("a"), draft, None);
        assert_eq!(writing.draft.text, "<div>x</div>");
        let shown = "data:image/png;base64,AAAA".to_owned();
        writing.pictures.insert("cid:1@x".to_owned(), shown.clone());
        writing.take(&format!("<b onclick=\"x()\">Hi</b><img src=\"{shown}\">"));
        assert_eq!(writing.draft.text, "<b>Hi</b><img src=\"cid:1@x\">");
        assert!(writing.changed.is_some());
        let whole = writing.whole().expect("whole");
        assert!(whole.text.ends_with("before</div>"));
    }

    #[test]
    fn half_an_address_doesnt_stop_saving_but_stops_sending() {
        let mut writing = Writing::new(account("a"), Draft::default(), None);
        writing.to = "ada@example.org, b".to_owned();
        assert_eq!(writing.so_far().to.len(), 1);
        assert!(writing.whole().is_err());
    }
}
