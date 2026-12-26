//! Proton Mail for Mail.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, MutexGuard, PoisonError};

use async_trait::async_trait;
use bytes::Bytes;
use proton_api::{
    ActionResult, ApiClient, Delivery, DraftAction, EventId, Flags, FolderSort, Label, LabelId,
    LabelKind, MailSettings, Message, MessageId, MessageQuery, NewsletterMove, SENDER_BLOCKED,
    SENDER_INBOX, SENDER_SPAM, SenderRuleId, Setting as OneSetting, Unsubscribe, WholeMessage,
    folders,
};
use proton_auth::AccountKeys;
use proton_crypto::Verification;
use proton_mail::{FileForDraft, Mailbox, Password, SendOptions, sieve};
use tokio::sync::Mutex;

use crate::service::{
    Address, AddressId, Answer, Change, Contact, ConversationId, Draft, Each, FileId, Filter,
    Folder, FolderId, Group, Kind, Listed, Mail, MailFile, MailId, NewFile, NewFilter, Newsletter,
    NewsletterChange, NewsletterId, OpenMail, Origin, Person, Protection, Query, Role, RuleId,
    SavedDraft, Sender, SenderRule, Sending, Sent, Setting, Text, Unsubscribing, Verdict, Warning,
    Where,
};
use crate::services::{Extra, Has};
use crate::{MailService, Problem, letter};

/// What folders are for, and their labels.
const ROLES: [(Role, &str); 10] = [
    (Role::Inbox, folders::INBOX),
    (Role::Drafts, folders::DRAFTS),
    (Role::Sent, folders::SENT),
    (Role::Scheduled, folders::SCHEDULED),
    (Role::Snoozed, folders::SNOOZED),
    (Role::Archive, folders::ARCHIVE),
    (Role::Spam, folders::SPAM),
    (Role::Trash, folders::TRASH),
    (Role::All, folders::ALL_MAIL),
    (Role::Starred, folders::STARRED),
];

/// Proton Mail in the browser.
pub(crate) const WEBSITE: &str = "https://mail.proton.me/";

/// How Proton's own apps mark the mail before, in HTML.
const QUOTE: &str = "<div class=\"protonmail_quote\">";

/// What Proton has. Found by trying it on a free account.
pub(crate) fn has(extra: Extra) -> Has {
    match extra {
        // Says Proton. Its servers took any time on a free account too.
        Extra::AnyTime => Has::Paid,
        Extra::Snooze
        | Extra::SendLater
        | Extra::ReaderPassword
        | Extra::SendExpiring
        | Extra::DeleteAutomatically
        | Extra::AskReceipt
        | Extra::Keys
        | Extra::Labels
        | Extra::Categories
        | Extra::AllMail
        | Extra::ReportPhishing
        | Extra::Newsletters
        | Extra::Filters
        | Extra::SenderRules
        | Extra::Contacts => Has::Yes,
        // It can't read the mails that it keeps.
        Extra::SearchText => Has::No,
    }
}

/// The color of new folders and labels, Proton's first.
const COLOR: &str = "#8080FF";
/// How the ID of a file inside an encrypted mail starts.
const INSIDE: &str = "inside:";

/// The mail of a Proton account.
pub struct Proton {
    mailbox: Mailbox,
    /// Drafts as Proton answered last. Held while one is saved, so that two
    /// changes never cross.
    drafts: Mutex<HashMap<MailId, WholeMessage>>,
    /// Where the account's changes were read last.
    seen: Mutex<Option<EventId>>,
    /// What was deleted for good. Proton's search still lists it for some
    /// seconds.
    deleted: std::sync::Mutex<HashSet<MailId>>,
}

fn message_id(id: &MailId) -> MessageId {
    MessageId::new(&*id.0)
}

fn label_id(place: &Where) -> LabelId {
    match place {
        Where::Folder(id) => LabelId::new(&*id.0),
        Where::Role(wanted) => {
            let found = ROLES.iter().find(|(role, _)| role == wanted);
            LabelId::new(found.map_or(folders::ALL_MAIL, |(_, label)| label))
        }
    }
}

fn person(person: proton_api::Person) -> Person {
    Person {
        name: person.name,
        email: person.address,
    }
}

fn people(list: Vec<proton_api::Person>) -> Vec<Person> {
    list.into_iter().map(person).collect()
}

fn to_proton(list: &[Person]) -> Vec<proton_api::Person> {
    let one = |person: &Person| proton_api::Person {
        name: person.name.trim().to_owned(),
        address: person.email.trim().to_owned(),
        is_proton: false,
    };
    list.iter().map(one).collect()
}

fn roles(message: &Message) -> Vec<Role> {
    let is = |label: &str| message.label_ids.iter().any(|id| id.as_str() == label);
    let mut roles: Vec<Role> = ROLES
        .iter()
        .filter(|(_, label)| is(label))
        .map(|(role, _)| *role)
        .collect();
    // A draft stays one wherever it is moved. One that is on its way isn't.
    let flags = message.flags;
    let open =
        !flags.has(Flags::SENT) && !flags.has(Flags::RECEIVED) && !flags.has(Flags::SCHEDULED);
    roles.retain(|role| *role != Role::Drafts);
    if open && (is(folders::ALL_DRAFTS) || is(folders::DRAFTS)) {
        roles.push(Role::Drafts);
    }
    roles
}

fn mail(message: Message) -> Mail {
    let flags = message.flags;
    let warnings = [
        (Flags::PHISHING, Warning::Phishing),
        (Flags::SUSPICIOUS, Warning::Suspicious),
        (Flags::DMARC_FAIL, Warning::NotFromThere),
    ];
    let warning = warnings.into_iter().find(|(flag, _)| flags.has(*flag));
    let time = |time: i64| (time > 0).then_some(time);
    Mail {
        roles: roles(&message),
        id: MailId(message.id.to_string()),
        conversation: ConversationId(message.conversation_id.to_string()),
        address: AddressId(message.address_id.to_string()),
        subject: message.subject,
        from: person(message.sender),
        to: people(message.to_list),
        cc: people(message.cc_list),
        bcc: people(message.bcc_list),
        time: message.time,
        size: message.size,
        files: message.num_attachments,
        folders: message
            .label_ids
            .iter()
            .map(|id| FolderId(id.to_string()))
            .collect(),
        unread: message.unread,
        answered: message.is_replied || message.is_replied_all,
        forwarded: message.is_forwarded,
        own: !flags.has(Flags::RECEIVED),
        expires: time(message.expiration_time),
        snoozed: time(message.snooze_time),
        warning: warning.map(|(_, warning)| warning),
    }
}

fn file(file: proton_mail::MailFile) -> MailFile {
    MailFile {
        id: FileId(match file.id {
            proton_mail::FileId::Stored(id) => id.to_string(),
            proton_mail::FileId::Inside(at) => format!("{INSIDE}{at}"),
        }),
        name: file.name,
        size: file.size,
        media_type: file.mime_type,
        content_id: file.content_id,
    }
}

fn file_id(id: &FileId) -> proton_mail::FileId {
    let inside = id.0.strip_prefix(INSIDE).and_then(|at| at.parse().ok());
    inside.map_or_else(
        || proton_mail::FileId::Stored(proton_api::AttachmentId::new(&*id.0)),
        proton_mail::FileId::Inside,
    )
}

fn each(results: Vec<ActionResult>) -> Each {
    let results = results.into_iter();
    results
        .map(|one| {
            let id = MailId(one.id.to_string());
            (id, one.result.map_err(Problem::from))
        })
        .collect()
}

fn folder(label: Label, kind: Kind) -> Folder {
    Folder {
        name: if kind == Kind::Folder && !label.path.is_empty() {
            label.path
        } else {
            label.name
        },
        id: FolderId(label.id.to_string()),
        kind,
        color: Some(label.color),
        parent: label.parent_id.map(|id| FolderId(id.to_string())),
        total: 0,
        unread: 0,
    }
}

fn unsubscribing(ways: &Unsubscribe) -> Option<Unsubscribing> {
    if ways.one_click.is_some() || ways.mailto.as_ref().is_some_and(|m| !m.to_list.is_empty()) {
        return Some(Unsubscribing::Direct);
    }
    let page = ways.http_client.clone()?;
    page.starts_with("https://")
        .then_some(Unsubscribing::Page(page))
}

fn label_kind(kind: Kind) -> Result<LabelKind, Problem> {
    match kind {
        Kind::Folder => Ok(LabelKind::Folder),
        Kind::Label => Ok(LabelKind::Label),
        Kind::Fixed(_) | Kind::Category => Err(Problem::Other(
            "This folder belongs to the service and can't be changed.".to_owned(),
        )),
    }
}

impl Proton {
    /// Opens the mail of an account.
    #[must_use]
    pub fn new(api: Arc<ApiClient>, keys: AccountKeys) -> Self {
        Self {
            mailbox: Mailbox::new(api, keys),
            drafts: Mutex::default(),
            seen: Mutex::default(),
            deleted: std::sync::Mutex::default(),
        }
    }

    fn deleted(&self) -> MutexGuard<'_, HashSet<MailId>> {
        self.deleted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn api(&self) -> &ApiClient {
        self.mailbox.api()
    }

    async fn own_labels(&self) -> Result<Vec<(Kind, Label)>, Problem> {
        let (made, labels) = futures_util::try_join!(
            self.api().labels(LabelKind::Folder),
            self.api().labels(LabelKind::Label)
        )?;
        let made = made.into_iter().map(|label| (Kind::Folder, label));
        let labels = labels.into_iter().map(|label| (Kind::Label, label));
        Ok(made.chain(labels).collect())
    }

    fn draft(draft: &Draft) -> proton_mail::Draft {
        proton_mail::Draft {
            from: proton_api::AddressId::new(&*draft.from.0),
            to: to_proton(&draft.to),
            cc: to_proton(&draft.cc),
            bcc: to_proton(&draft.bcc),
            subject: draft.subject.clone(),
            text: draft.text.replace(letter::QUOTE, QUOTE),
            html: draft.html,
            ask_receipt: draft.ask_receipt,
            attach_key: draft.attach_key,
            right_to_left: draft.right_to_left,
        }
    }

    /// Sends the mail that unsubscribes from a list.
    async fn unsubscribe_by_mail(
        &self,
        from: &WholeMessage,
        how: &proton_api::UnsubscribeMail,
    ) -> Result<(), Problem> {
        let to = how.to_list.iter().map(|address| proton_api::Person {
            address: address.clone(),
            ..proton_api::Person::default()
        });
        let or = |text: &str| {
            if text.trim().is_empty() {
                "unsubscribe".to_owned()
            } else {
                text.to_owned()
            }
        };
        let draft = proton_mail::Draft {
            from: from.about.address_id.clone(),
            to: to.collect(),
            subject: or(&how.subject),
            text: or(&how.body),
            ..proton_mail::Draft::default()
        };
        let saved = self.mailbox.create_draft(&draft, None).await?;
        let options = SendOptions::default();
        self.mailbox.send(saved, &draft, &options).await?;
        Ok(())
    }
}

/// The settings, as the user sees them.
#[expect(clippy::too_many_lines, reason = "it is one list")]
fn settings(now: &MailSettings) -> Vec<Setting> {
    let switch = |id, group, name, on: bool| Setting {
        id,
        group,
        name,
        values: vec![("on", "On"), ("off", "Off")],
        value: if on { "on" } else { "off" }.to_owned(),
        paid: false,
    };
    vec![
        switch(
            "conversations",
            Group::Inbox,
            "Group conversations",
            now.view_mode == 0,
        ),
        Setting {
            paid: true,
            ..switch(
                "auto-delete",
                Group::Inbox,
                "Empty spam and trash after 30 days",
                now.auto_delete_days.is_some_and(|days| days > 0),
            )
        },
        switch(
            "remote-pictures",
            Group::Reading,
            "Load remote images",
            !now.hide_remote_images,
        ),
        switch(
            "embedded-pictures",
            Group::Reading,
            "Load embedded images",
            !now.hide_embedded_images,
        ),
        switch(
            "block-tracking",
            Group::Reading,
            "Block email tracking",
            now.image_proxy != 0,
        ),
        switch(
            "confirm-links",
            Group::Reading,
            "Confirm links before opening",
            now.confirm_link,
        ),
        Setting {
            id: "format",
            group: Group::Writing,
            name: "Format",
            values: vec![("rich", "Rich text"), ("plain", "Plain text")],
            value: if now.draft_mime_type == "text/plain" {
                "plain"
            } else {
                "rich"
            }
            .to_owned(),
            paid: false,
        },
        Setting {
            id: "direction",
            group: Group::Writing,
            name: "Text direction",
            values: vec![("ltr", "Left to right"), ("rtl", "Right to left")],
            value: if now.right_to_left { "rtl" } else { "ltr" }.to_owned(),
            paid: false,
        },
        Setting {
            id: "undo-send",
            group: Group::Writing,
            name: "Undo send",
            values: vec![
                ("0", "Off"),
                ("5", "5 seconds"),
                ("10", "10 seconds"),
                ("20", "20 seconds"),
            ],
            value: now.delay_send_seconds.to_string(),
            paid: false,
        },
        switch(
            "save-contacts",
            Group::Writing,
            "Save new contacts automatically",
            now.auto_save_contacts,
        ),
        // On a free plan it is on, and stays on.
        Setting {
            paid: true,
            ..switch(
                "footer",
                Group::Writing,
                "Proton footer",
                now.proton_line != 0,
            )
        },
        switch(
            "sign",
            Group::Encryption,
            "Sign mail to other services",
            now.sign,
        ),
        switch(
            "attach-key",
            Group::Encryption,
            "Attach public key",
            now.attach_public_key,
        ),
        Setting {
            id: "pgp-format",
            group: Group::Encryption,
            name: "PGP format",
            values: vec![("mime", "PGP/MIME"), ("inline", "PGP/Inline")],
            value: if now.pgp_scheme == 8 {
                "inline"
            } else {
                "mime"
            }
            .to_owned(),
            paid: false,
        },
    ]
}

/// The change that gives a setting this value.
fn setting(id: &str, value: &str) -> Option<OneSetting> {
    let known = settings(&MailSettings::default());
    let known = known.into_iter().find(|setting| setting.id == id)?;
    known.values.iter().find(|(one, _)| *one == value)?;
    let on = value == "on";
    Some(match id {
        "conversations" => OneSetting::Conversations(on),
        "auto-delete" => OneSetting::AutoDelete(on),
        "remote-pictures" => OneSetting::HideRemoteImages(!on),
        "embedded-pictures" => OneSetting::HideEmbeddedImages(!on),
        "block-tracking" => OneSetting::ImageProxy(on),
        "confirm-links" => OneSetting::ConfirmLink(on),
        "format" => OneSetting::PlainText(value == "plain"),
        "direction" => OneSetting::RightToLeft(value == "rtl"),
        "undo-send" => OneSetting::UndoSeconds(value.parse().ok()?),
        "save-contacts" => OneSetting::AutoSaveContacts(on),
        "footer" => OneSetting::ProtonLine(on),
        "sign" => OneSetting::Sign(on),
        "attach-key" => OneSetting::AttachPublicKey(on),
        "pgp-format" => OneSetting::PgpInline(value == "inline"),
        _ => return None,
    })
}

#[async_trait]
impl MailService for Proton {
    async fn addresses(&self) -> Result<Vec<Address>, Problem> {
        let settings = self.mailbox.settings().await?;
        let addresses = self.mailbox.addresses().await?.into_iter();
        let footer = if settings.proton_line == 0 {
            String::new()
        } else {
            settings.proton_line_text
        };
        Ok(addresses
            .map(|own| Address {
                id: AddressId(own.id.to_string()),
                email: own.email,
                name: own.name,
                signature: own.signature,
                footer: footer.clone(),
                can_send: own.can_send,
                fingerprint: own.fingerprint,
            })
            .collect())
    }

    async fn change_address(
        &self,
        id: &AddressId,
        name: &str,
        signature: &str,
    ) -> Result<(), Problem> {
        let id = proton_api::AddressId::new(&*id.0);
        self.api().change_address(&id, name, signature).await?;
        self.mailbox.forget_settings().await;
        Ok(())
    }

    async fn folders(&self) -> Result<Vec<Folder>, Problem> {
        let (made, counts) = futures_util::join!(self.own_labels(), self.api().message_counts());
        let (made, counts) = (made?, counts?);
        let fixed = |id: &str, name: &str, kind| Folder {
            id: FolderId(id.to_owned()),
            name: name.to_owned(),
            kind,
            color: None,
            parent: None,
            total: 0,
            unread: 0,
        };
        let mut all: Vec<Folder> = Role::ALL
            .iter()
            .map(|(role, name)| {
                let id = label_id(&Where::Role(*role));
                fixed(id.as_str(), name, Kind::Fixed(*role))
            })
            .collect();
        let categories = folders::CATEGORIES.iter();
        all.extend(categories.map(|(id, name)| fixed(id, name, Kind::Category)));
        all.extend(made.into_iter().map(|(kind, label)| folder(label, kind)));
        for folder in &mut all {
            let count = counts.iter().find(|c| c.label_id.as_str() == folder.id.0);
            if let Some(count) = count {
                (folder.total, folder.unread) = (count.total, count.unread);
            }
        }
        Ok(all)
    }

    async fn create_folder(
        &self,
        kind: Kind,
        name: &str,
        parent: Option<&FolderId>,
    ) -> Result<FolderId, Problem> {
        let sort = FolderSort {
            name: name.trim().to_owned(),
            color: COLOR.to_owned(),
            parent: parent.map(|id| LabelId::new(&*id.0)),
        };
        if sort.name.is_empty() {
            return Err(Problem::NoName);
        }
        let made = self.api().create_label(label_kind(kind)?, &sort).await?;
        Ok(FolderId(made.id.to_string()))
    }

    async fn rename_folder(&self, id: &FolderId, name: &str) -> Result<(), Problem> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Problem::NoName);
        }
        let known = self.own_labels().await?.into_iter();
        let mut known = known.filter(|(_, label)| label.id.as_str() == id.0);
        let (_, known) = known.next().ok_or(Problem::Gone)?;
        let sort = FolderSort {
            name: name.to_owned(),
            color: known.color,
            parent: known.parent_id,
        };
        self.api().update_label(&known.id, &sort).await?;
        Ok(())
    }

    async fn delete_folder(&self, id: &FolderId) -> Result<(), Problem> {
        Ok(self.api().delete_label(&LabelId::new(&*id.0)).await?)
    }

    async fn list(&self, query: &Query) -> Result<Listed, Problem> {
        let asked = MessageQuery {
            label: Some(label_id(&query.place)),
            page: query.page,
            page_size: 0,
            oldest_first: query.oldest_first,
            begin: query.begin,
            end: query.end,
            keyword: query.words.clone(),
            from: query.from.clone(),
            to: query.to.clone(),
            subject: query.subject.clone(),
            attachments: query.files.then_some(true),
            starred: query.starred.then_some(true),
            unread: query.unread.then_some(true),
            address: query
                .address
                .as_ref()
                .map(|id| proton_api::AddressId::new(&*id.0)),
            newsletter: query
                .newsletter
                .as_ref()
                .map(|id| proton_api::NewsletterId::new(&*id.0)),
            id: None,
        };
        let (messages, total) = self.api().messages(&asked).await?;
        let listed = messages.len();
        let mut mails: Vec<Mail> = messages.into_iter().map(mail).collect();
        let deleted = self.deleted();
        mails.retain(|mail| !deleted.contains(&mail.id));
        Ok(Listed {
            total: total.saturating_sub(listed - mails.len()),
            mails,
            page_size: proton_api::MESSAGES_PAGE,
        })
    }

    async fn mail(&self, id: &MailId) -> Result<Mail, Problem> {
        let asked = MessageQuery {
            id: Some(message_id(id)),
            ..MessageQuery::default()
        };
        let (messages, _) = self.api().messages(&asked).await?;
        let mut found = messages.into_iter().filter(|one| one.id.as_str() == id.0);
        Ok(mail(found.next().ok_or(Problem::Gone)?))
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Vec<Mail>, Problem> {
        let id = proton_api::ConversationId::new(&*id.0);
        let mut mails: Vec<Mail> = self
            .api()
            .conversation(&id)
            .await?
            .into_iter()
            .map(mail)
            .collect();
        mails.sort_by_key(|mail| mail.time);
        Ok(mails)
    }

    async fn read(&self, id: &MailId) -> Result<OpenMail, Problem> {
        let open = self.mailbox.open(&message_id(id)).await?;
        let flags = open.about.flags;
        let sender = match (&open.security.signature, open.security.trusted) {
            (Verification::Valid, true) => Sender::Trusted,
            (Verification::Valid, false) => Sender::Verified,
            (Verification::NotSigned, _) => Sender::Unknown,
            // Without a key to compare with, it says nothing.
            (Verification::Invalid(_), _) if !open.security.checked => Sender::Unknown,
            (Verification::Invalid(_), _) => Sender::Wrong,
        };
        let ways = open.unsubscribe.as_ref();
        Ok(OpenMail {
            wants_receipt: open.wants_receipt,
            unsubscribing: ways
                .filter(|_| !flags.has(Flags::UNSUBSCRIBED))
                .and_then(unsubscribing),
            mail: mail(open.about),
            text: match open.text {
                proton_mail::Text::Html(text) => Text::Html(text),
                proton_mail::Text::Plain(text) => Text::Plain(text),
                proton_mail::Text::Locked(why) => Text::Locked(why),
            },
            files: open.files.into_iter().map(file).collect(),
            end_to_end: open.security.end_to_end,
            stored_encrypted: true,
            sender,
            reply_to: people(open.reply_to),
            header: open.header,
            right_to_left: open.right_to_left,
        })
    }

    async fn file(&self, mail: &MailId, file: &FileId) -> Result<Bytes, Problem> {
        Ok(self.mailbox.file(&message_id(mail), &file_id(file)).await?)
    }

    async fn picture(&self, url: &str) -> Result<Bytes, Problem> {
        Ok(self.api().remote_image(url).await?)
    }

    async fn whole(&self, id: &MailId) -> Result<String, Problem> {
        Ok(self.mailbox.whole(&message_id(id)).await?)
    }

    async fn change(&self, mails: &[Mail], change: &Change) -> Result<Each, Problem> {
        let ids: Vec<MessageId> = mails.iter().map(|mail| message_id(&mail.id)).collect();
        let api = self.api();
        let starred = label_id(&Where::Role(Role::Starred));
        let results = match change {
            Change::Read(read) => api.mark_messages(&ids, *read).await?,
            Change::Star(true) => api.label_messages(&ids, &starred).await?,
            Change::Star(false) => api.unlabel_messages(&ids, &starred).await?,
            Change::Move(to) => api.label_messages(&ids, &label_id(to)).await?,
            Change::Label(id, true) => api.label_messages(&ids, &LabelId::new(&*id.0)).await?,
            Change::Label(id, false) => api.unlabel_messages(&ids, &LabelId::new(&*id.0)).await?,
            Change::Expire(time) => api.expire_messages(&ids, *time).await?,
            Change::DeleteForever => {
                let mut all = Each::new();
                let mut left: Vec<&Mail> = mails.iter().collect();
                // Proton wants to know the folder they are deleted from.
                for role in [Role::Trash, Role::Spam, Role::Drafts] {
                    let (here, others): (Vec<&Mail>, Vec<&Mail>) =
                        left.into_iter().partition(|mail| mail.is_in(role));
                    left = others;
                    if here.is_empty() {
                        continue;
                    }
                    let ids: Vec<MessageId> =
                        here.iter().map(|mail| message_id(&mail.id)).collect();
                    let from = label_id(&Where::Role(role));
                    all.extend(each(api.delete_messages(&ids, &from).await?));
                }
                let done = all.iter().filter(|(_, result)| result.is_ok());
                self.deleted().extend(done.map(|(id, _)| id.clone()));
                let left = left.into_iter();
                all.extend(left.map(|mail| (mail.id.clone(), Err(Problem::NotInTrash))));
                return Ok(all);
            }
        };
        Ok(each(results))
    }

    async fn snooze(&self, id: &ConversationId, until: Option<i64>) -> Result<(), Problem> {
        let id = proton_api::ConversationId::new(&*id.0);
        match until {
            Some(until) => self.api().snooze(&id, until).await?,
            None => self.api().unsnooze(&id).await?,
        }
        Ok(())
    }

    async fn report_phishing(&self, id: &MailId) -> Result<(), Problem> {
        Ok(self.mailbox.report_phishing(&message_id(id)).await?)
    }

    async fn mark_safe(&self, id: &MailId) -> Result<(), Problem> {
        Ok(self.api().mark_safe(&message_id(id)).await?)
    }

    async fn send_receipt(&self, id: &MailId) -> Result<(), Problem> {
        Ok(self.api().send_receipt(&message_id(id)).await?)
    }

    async fn unsubscribe(&self, id: &MailId) -> Result<(), Problem> {
        let id = message_id(id);
        let mail = self.api().message(&id).await?;
        let ways = mail.unsubscribe_methods.clone().unwrap_or_default();
        if ways.one_click.is_some() {
            return Ok(self.api().unsubscribe(&id).await?);
        }
        let how = ways.mailto.filter(|how| !how.to_list.is_empty());
        let how = how.ok_or_else(|| {
            Problem::Other("This mail doesn't say how to unsubscribe.".to_owned())
        })?;
        self.unsubscribe_by_mail(&mail, &how).await?;
        Ok(self.api().mark_unsubscribed(&id).await?)
    }

    async fn save_draft(
        &self,
        known: Option<&MailId>,
        draft: &Draft,
        origin: Option<&Origin>,
    ) -> Result<SavedDraft, Problem> {
        let content = Self::draft(draft);
        let mut drafts = self.drafts.lock().await;
        let saved = if let Some(id) = known {
            let before = match drafts.remove(id) {
                Some(before) => before,
                None => self.api().message(&message_id(id)).await?,
            };
            match self.mailbox.update_draft(&before, &content).await {
                Ok(saved) => saved,
                Err(error) => {
                    drafts.insert(id.clone(), before);
                    return Err(error.into());
                }
            }
        } else if let Some(origin) = origin {
            let parent = message_id(&origin.mail);
            let action = match origin.how {
                Answer::Reply => DraftAction::Reply,
                Answer::ReplyAll => DraftAction::ReplyAll,
                Answer::Forward => DraftAction::Forward,
            };
            let (mut stored, mut inside) = (Vec::new(), Vec::new());
            for id in &origin.files {
                match file_id(id) {
                    proton_mail::FileId::Stored(id) => stored.push(id),
                    id @ proton_mail::FileId::Inside(_) => inside.push(id),
                }
            }
            let with = Some((&parent, action, &*stored));
            // What is inside an encrypted mail is taken out before anything is
            // saved, so that a draft never lacks a file without a word.
            let mut files = Vec::new();
            if !inside.is_empty() {
                let listed = self.mailbox.open(&parent).await?.files;
                for id in inside {
                    let about = listed.iter().find(|file| file.id == id);
                    let about = about.ok_or(Problem::Gone)?;
                    files.push(FileForDraft {
                        name: about.name.clone(),
                        mime_type: about.mime_type.clone(),
                        content_id: about.content_id.clone(),
                        content: self.mailbox.file(&parent, &id).await?,
                    });
                }
            }
            let mut saved = self.mailbox.create_draft(&content, with).await?;
            for file in files {
                self.mailbox.add_file(&mut saved, file).await?;
            }
            saved
        } else {
            self.mailbox.create_draft(&content, None).await?
        };
        let id = MailId(saved.about.id.to_string());
        let files = proton_mail::files_of(&saved)
            .into_iter()
            .map(file)
            .collect();
        drafts.insert(id.clone(), saved);
        Ok(SavedDraft { id, files })
    }

    async fn open_draft(&self, id: &MailId) -> Result<(Draft, Vec<MailFile>), Problem> {
        let mut drafts = self.drafts.lock().await;
        let (saved, draft) = self.mailbox.open_draft(&message_id(id)).await?;
        let files = proton_mail::files_of(&saved)
            .into_iter()
            .map(file)
            .collect();
        drafts.insert(id.clone(), saved);
        let draft = Draft {
            from: AddressId(draft.from.to_string()),
            to: people(draft.to),
            cc: people(draft.cc),
            bcc: people(draft.bcc),
            subject: draft.subject,
            text: draft.text.replace(QUOTE, letter::QUOTE),
            html: draft.html,
            ask_receipt: draft.ask_receipt,
            attach_key: draft.attach_key,
            right_to_left: draft.right_to_left,
        };
        Ok((draft, files))
    }

    async fn add_file(&self, id: &MailId, new: NewFile) -> Result<MailFile, Problem> {
        let mut drafts = self.drafts.lock().await;
        let saved = match drafts.entry(id.clone()) {
            std::collections::hash_map::Entry::Occupied(known) => known.into_mut(),
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert(self.api().message(&message_id(id)).await?)
            }
        };
        let new = FileForDraft {
            name: new.name,
            mime_type: new.media_type,
            content_id: new.content_id,
            content: new.content,
        };
        let added = self.mailbox.add_file(saved, new).await?;
        Ok(file(proton_mail::file_of(&added)))
    }

    async fn remove_file(&self, id: &MailId, file: &FileId) -> Result<(), Problem> {
        let mut drafts = self.drafts.lock().await;
        let saved = match drafts.entry(id.clone()) {
            std::collections::hash_map::Entry::Occupied(known) => known.into_mut(),
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert(self.api().message(&message_id(id)).await?)
            }
        };
        let file = proton_api::AttachmentId::new(&*file.0);
        Ok(self.mailbox.remove_file(saved, &file).await?)
    }

    async fn discard_draft(&self, id: &MailId) -> Result<(), Problem> {
        let mut drafts = self.drafts.lock().await;
        self.mailbox.discard_draft(&message_id(id)).await?;
        drafts.remove(id);
        self.deleted().insert(id.clone());
        Ok(())
    }

    async fn send(&self, id: &MailId, draft: &Draft, sending: &Sending) -> Result<Sent, Problem> {
        let mut drafts = self.drafts.lock().await;
        let saved = match drafts.get(id) {
            Some(saved) => saved.clone(),
            None => self.api().message(&message_id(id)).await?,
        };
        let undo_seconds = match sending.at {
            Some(_) => 0,
            None => self.mailbox.settings().await?.delay_send_seconds,
        };
        let options = SendOptions {
            password: sending.password.as_ref().map(|(text, hint)| Password {
                text: text.clone(),
                hint: hint.clone(),
            }),
            delivery: Delivery {
                undo_seconds,
                at: sending.at,
                expires_in: sending.expires_in,
                save_contacts: None,
            },
        };
        let sent = self
            .mailbox
            .send(saved, &Self::draft(draft), &options)
            .await;
        // Whatever happened, what is known of the draft is old now.
        drafts.remove(id);
        Ok(Sent {
            id: MailId(sent?.to_string()),
            undo_seconds,
        })
    }

    async fn undo_send(&self, id: &MailId) -> Result<(), Problem> {
        Ok(self.api().cancel_sending(&message_id(id)).await?)
    }

    async fn protection(&self, email: &str, password: bool) -> Result<Protection, Problem> {
        Ok(match self.mailbox.protection(email, password).await? {
            proton_mail::Protection::Proton => Protection::SameService,
            proton_mail::Protection::Pgp => Protection::Pgp,
            proton_mail::Protection::Password => Protection::Password,
            proton_mail::Protection::Open => Protection::Open,
        })
    }

    async fn contacts(&self) -> Result<Vec<Contact>, Problem> {
        let (people, groups) = futures_util::join!(
            self.mailbox.suggestions(),
            self.api().labels(LabelKind::ContactGroup)
        );
        let groups = groups?;
        let named = |id: &LabelId| {
            let group = groups.iter().find(|group| group.id == *id);
            group.map(|group| group.name.clone())
        };
        Ok(people?
            .into_iter()
            .map(|one| Contact {
                groups: one.groups.iter().filter_map(named).collect(),
                person: Person {
                    name: one.name,
                    email: one.email,
                },
            })
            .collect())
    }

    async fn save_contact(&self, person: &Person) -> Result<(), Problem> {
        self.mailbox
            .save_contact(&person.name, &person.email)
            .await?;
        Ok(())
    }

    async fn trust_key(&self, person: &Person, key: &str) -> Result<String, Problem> {
        let trusted = self.mailbox.trust_key(&person.name, &person.email, key);
        Ok(trusted.await?)
    }

    async fn newsletters(&self) -> Result<Vec<Newsletter>, Problem> {
        let mut all = Vec::new();
        let mut next = None;
        loop {
            let page = self.api().newsletters(next.as_deref()).await?;
            all.extend(page.list);
            if page.next.is_none() || page.next == next {
                break;
            }
            next = page.next;
        }
        all.retain(|one| !one.hidden);
        Ok(all
            .into_iter()
            .map(|one| Newsletter {
                id: NewsletterId(one.id.to_string()),
                name: one.name,
                sender: one.sender_address,
                mails: one.received_message_count,
                unread: one.unread_message_count,
                last: one.last_received_time,
                last_read: one.last_read_time,
                unsubscribed: one.unsubscribed,
            })
            .collect())
    }

    async fn change_newsletter(
        &self,
        id: &NewsletterId,
        change: &NewsletterChange,
    ) -> Result<Option<String>, Problem> {
        let api = self.api();
        let id = proton_api::NewsletterId::new(&*id.0);
        match change {
            NewsletterChange::Unsubscribe => {
                let mut next = None;
                let known = loop {
                    let page = api.newsletters(next.as_deref()).await?;
                    if let Some(known) = page.list.into_iter().find(|one| one.id == id) {
                        break known;
                    }
                    if page.next.is_none() || page.next == next {
                        return Err(Problem::Gone);
                    }
                    next = page.next;
                };
                let ways = known.unsubscribe_methods.unwrap_or_default();
                if ways.one_click.is_some() {
                    api.unsubscribe_newsletter(&id).await?;
                } else if let Some(how) = ways.mailto.filter(|how| !how.to_list.is_empty()) {
                    // It goes from the address that gets the newsletter.
                    let asked = MessageQuery {
                        newsletter: Some(id.clone()),
                        page_size: 1,
                        ..MessageQuery::default()
                    };
                    let (mails, _) = api.messages(&asked).await?;
                    let last = mails.into_iter().next().ok_or(Problem::Gone)?;
                    let from = WholeMessage {
                        about: last,
                        ..WholeMessage::default()
                    };
                    self.unsubscribe_by_mail(&from, &how).await?;
                    api.mark_newsletter_unsubscribed(&id).await?;
                } else if let Some(page) = ways.http_client.filter(|p| p.starts_with("https://")) {
                    return Ok(Some(page));
                } else {
                    return Err(Problem::Other(
                        "This newsletter doesn't say how to unsubscribe. Block the sender instead."
                            .to_owned(),
                    ));
                }
            }
            NewsletterChange::Unsubscribed => api.mark_newsletter_unsubscribed(&id).await?,
            NewsletterChange::Sort {
                to,
                read,
                existing,
                new,
            } => {
                let how = NewsletterMove {
                    to: to.as_ref().map(label_id),
                    mark_read: *read,
                    existing: *existing,
                    new: *new,
                };
                api.move_newsletter(&id, &how).await?;
            }
            NewsletterChange::Forget => api.forget_newsletter(&id).await?,
        }
        Ok(None)
    }

    async fn filters(&self) -> Result<Vec<Filter>, Problem> {
        let filters = self.api().filters().await?.into_iter();
        Ok(filters
            .map(|filter| Filter {
                id: RuleId(filter.id.to_string()),
                name: filter.name,
                on: filter.is_on,
            })
            .collect())
    }

    async fn create_filter(&self, filter: &NewFilter) -> Result<(), Problem> {
        let name = filter.name.trim();
        if name.is_empty() {
            return Err(Problem::NoName);
        }
        if filter.conditions.iter().all(|c| c.text.trim().is_empty()) {
            return Err(Problem::Other(
                "Write what the filter looks for first.".to_owned(),
            ));
        }
        let mut conditions = filter.conditions.clone();
        conditions.retain(|condition| !condition.text.trim().is_empty());
        let sieve = sieve::write(&conditions, filter.all, &filter.then);
        let mistakes = self.api().check_filter(&sieve).await?;
        if let Some(mistake) = mistakes.first() {
            return Err(Problem::Other(format!("Proton said: {mistake}")));
        }
        self.api().create_filter(name, &sieve).await?;
        Ok(())
    }

    async fn switch_filter(&self, id: &RuleId, on: bool) -> Result<(), Problem> {
        let id = proton_api::FilterId::new(&*id.0);
        Ok(self.api().switch_filter(&id, on).await?)
    }

    async fn delete_filter(&self, id: &RuleId) -> Result<(), Problem> {
        let id = proton_api::FilterId::new(&*id.0);
        Ok(self.api().delete_filter(&id).await?)
    }

    async fn sender_rules(&self) -> Result<Vec<SenderRule>, Problem> {
        let rules = self.api().sender_rules().await?.into_iter();
        Ok(rules
            .filter_map(|rule| {
                Some(SenderRule {
                    id: RuleId(rule.id.to_string()),
                    sender: rule.email.or(rule.domain)?,
                    verdict: match rule.location {
                        SENDER_INBOX => Verdict::Allow,
                        SENDER_BLOCKED => Verdict::Block,
                        SENDER_SPAM => Verdict::Spam,
                        _ => return None,
                    },
                })
            })
            .collect())
    }

    async fn set_sender(&self, email: &str, verdict: Verdict) -> Result<(), Problem> {
        let email = email.trim();
        if !email.contains('@') {
            return Err(Problem::BadEmail(email.to_owned()));
        }
        let location = match verdict {
            Verdict::Allow => SENDER_INBOX,
            Verdict::Spam => SENDER_SPAM,
            Verdict::Block => SENDER_BLOCKED,
        };
        self.api().set_sender_rule(email, location).await?;
        Ok(())
    }

    async fn forget_sender(&self, id: &RuleId) -> Result<(), Problem> {
        let id = SenderRuleId::new(&*id.0);
        Ok(self.api().delete_sender_rules(&[id]).await?)
    }

    async fn settings(&self) -> Result<Vec<Setting>, Problem> {
        Ok(settings(&self.mailbox.settings().await?))
    }

    async fn change_setting(&self, id: &str, value: &str) -> Result<(), Problem> {
        let change = setting(id, value).ok_or_else(|| {
            Problem::Other(format!("There is no setting {id} with the value {value}."))
        })?;
        self.api().change_mail_setting(&change).await?;
        self.mailbox.forget_settings().await;
        Ok(())
    }

    async fn changed(&self) -> Result<bool, Problem> {
        let mut seen = self.seen.lock().await;
        let Some(mut since) = seen.clone() else {
            *seen = Some(self.api().latest_event().await?);
            return Ok(false);
        };
        let mut changed = false;
        loop {
            let news = self.api().mail_changes(&since).await?;
            changed |= news.read_again || news.others || !news.messages.is_empty();
            if news.others || news.read_again {
                self.mailbox.forget_settings().await;
            }
            let more = news.more && news.next.as_ref() != Some(&since);
            if let Some(next) = news.next {
                since = next;
            }
            *seen = Some(since.clone());
            if !more {
                return Ok(changed);
            }
        }
    }

    fn web_page(&self, mail: &Mail) -> String {
        let folder = mail.roles.iter().find_map(|role| match role {
            Role::Inbox => Some("inbox"),
            Role::Drafts => Some("drafts"),
            Role::Sent => Some("sent"),
            Role::Archive => Some("archive"),
            Role::Spam => Some("spam"),
            Role::Trash => Some("trash"),
            Role::Scheduled => Some("scheduled"),
            _ => None,
        });
        // Conversations and single mails have the same form of address; a mail's
        // own ID works with both settings.
        format!(
            "{WEBSITE}u/0/{}/{}/{}",
            folder.unwrap_or("all-mail"),
            mail.conversation,
            mail.id
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(labels: &[&str], flags: Flags) -> Message {
        Message {
            label_ids: labels.iter().map(|id| LabelId::new(*id)).collect(),
            flags,
            ..Message::default()
        }
    }

    #[test]
    fn a_quote_has_the_mark_that_protons_apps_look_for() {
        let draft = Draft {
            text: format!("Hi{}before</div>", letter::QUOTE),
            ..Draft::default()
        };
        let sent = Proton::draft(&draft).text;
        assert_eq!(sent, "Hi<div class=\"protonmail_quote\">before</div>");
        assert_eq!(sent.replace(QUOTE, letter::QUOTE), draft.text);
    }

    #[test]
    fn a_draft_is_one_until_it_is_sent() {
        let draft = mail(message(&["1", "8", "5"], Flags::default()));
        assert!(draft.is_draft() && draft.own);
        assert!(mail(message(&["1", "3"], Flags::default())).is_draft());
        assert!(!mail(message(&["2", "7"], Flags::SENT)).is_draft());
        assert!(!mail(message(&["1", "12"], Flags::SCHEDULED)).is_draft());
        assert!(!mail(message(&["0"], Flags::RECEIVED)).own);
    }

    #[test]
    fn every_setting_can_have_each_of_its_values() {
        for known in settings(&MailSettings::default()) {
            for (value, _) in &known.values {
                assert!(setting(known.id, value).is_some(), "{}: {value}", known.id);
            }
            assert_eq!(setting(known.id, "nonsense"), None);
        }
        assert_eq!(setting("nonsense", "on"), None);
    }

    #[test]
    fn files_inside_a_mail_keep_their_place() {
        let inside = proton_mail::FileId::Inside(3);
        assert_eq!(file_id(&FileId("inside:3".to_owned())), inside);
        let stored = file_id(&FileId("abc==".to_owned()));
        assert!(matches!(stored, proton_mail::FileId::Stored(_)));
    }

    #[test]
    fn only_safe_pages_are_offered_for_unsubscribing() {
        let ways = |page: &str| Unsubscribe {
            http_client: Some(page.to_owned()),
            ..Unsubscribe::default()
        };
        assert!(unsubscribing(&ways("https://example.org/bye")).is_some());
        assert_eq!(unsubscribing(&ways("javascript:alert(1)")), None);
        assert_eq!(unsubscribing(&ways("http://example.org/bye")), None);
    }
}
