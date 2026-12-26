//! What Mail needs from a service, without a word about which one. Each
//! service implements it in a module of its own, and [`crate::services`] knows
//! which there are.

use std::fmt;

use async_trait::async_trait;
use bytes::Bytes;
pub use proton_mail::sieve::{Condition, Look, Then};
use serde::Serialize;

use crate::Problem;

macro_rules! ids {
    ($($(#[$about:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$about])*
        #[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )+};
}

ids! {
    /// A mail in one account.
    MailId,
    /// A folder or label in one account.
    FolderId,
    /// Mails that answer each other.
    ConversationId,
    /// One of the account's addresses.
    AddressId,
    /// A file in a mail.
    FileId,
    /// A newsletter.
    NewsletterId,
    /// A filter, or a rule for a sender.
    RuleId,
}

/// What a folder is for. Every service has these under its own names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// New mail.
    Inbox,
    /// Not sent yet.
    Drafts,
    /// Sent.
    Sent,
    /// To be sent later.
    Scheduled,
    /// Back in the inbox later.
    Snoozed,
    /// Kept, out of the way.
    Archive,
    /// Unwanted.
    Spam,
    /// Deleted.
    Trash,
    /// Everything. A service without such a folder looks in all of its own.
    All,
    /// What the user starred.
    Starred,
}

impl Role {
    /// Every role with its name, in the order of the side.
    pub const ALL: [(Self, &'static str); 10] = [
        (Self::Inbox, "Inbox"),
        (Self::Drafts, "Drafts"),
        (Self::Sent, "Sent"),
        (Self::Starred, "Starred"),
        (Self::Scheduled, "Scheduled"),
        (Self::Snoozed, "Snoozed"),
        (Self::Archive, "Archive"),
        (Self::Spam, "Spam"),
        (Self::Trash, "Trash"),
        (Self::All, "All mail"),
    ];

    /// Its name, for the user.
    #[must_use]
    pub fn name(self) -> &'static str {
        let found = Self::ALL.iter().find(|(role, _)| *role == self);
        found.map_or("", |(_, name)| name)
    }

    /// Whether mails can be moved there.
    #[must_use]
    pub fn takes_mail(self) -> bool {
        matches!(self, Self::Inbox | Self::Archive | Self::Spam | Self::Trash)
    }

    /// Whether a mail there can be deleted for good.
    #[must_use]
    pub fn deletes_for_good(self) -> bool {
        matches!(self, Self::Spam | Self::Trash | Self::Drafts)
    }
}

/// What kind of place for mails it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One that every account has.
    Fixed(Role),
    /// One that sorts the inbox, such as "Newsletters" or "Social".
    Category,
    /// A folder of the user. A mail is in one folder.
    Folder,
    /// A label of the user. A mail can have several.
    Label,
}

/// A place for mails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Which one.
    pub id: FolderId,
    /// Its name; for a folder in a folder with that one's name in front.
    pub name: String,
    /// What kind it is.
    pub kind: Kind,
    /// Its color, as `#rrggbb`, if the user gave it one.
    pub color: Option<String>,
    /// The folder it is in.
    pub parent: Option<FolderId>,
    /// How many mails it has.
    pub total: usize,
    /// How many of them are unread.
    pub unread: usize,
}

/// Somebody.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Person {
    /// The name; empty if there is none.
    pub name: String,
    /// The address.
    pub email: String,
}

impl Person {
    /// The name, or the address if there is none.
    #[must_use]
    pub fn shown(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.email
        } else {
            &self.name
        }
    }
}

impl fmt::Display for Person {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.name.trim().is_empty() || self.name == self.email {
            f.write_str(&self.email)
        } else {
            write!(f, "{} <{}>", self.name, self.email)
        }
    }
}

/// Why a mail is suspicious.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// The service takes it for phishing.
    Phishing,
    /// The service finds it suspicious.
    Suspicious,
    /// The sender's domain says that it isn't from there.
    NotFromThere,
}

impl Warning {
    /// What the user should know.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Phishing => {
                "Warning: this looks like phishing. Don't open its links or files, and don't answer."
            }
            Self::Suspicious => {
                "Warning: this mail is suspicious. Be careful with its links and files."
            }
            Self::NotFromThere => "Warning: this sender could not be verified. It may be phishing.",
        }
    }
}

/// A mail, as lists show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
pub struct Mail {
    /// Which one.
    pub id: MailId,
    /// The mails it belongs with.
    pub conversation: ConversationId,
    /// The account's address that it came to or goes from.
    pub address: AddressId,
    /// The subject.
    pub subject: String,
    /// Who sent it.
    pub from: Person,
    /// Who it is to.
    pub to: Vec<Person>,
    /// Who got a copy.
    pub cc: Vec<Person>,
    /// Who got a copy without the others knowing. Only on one's own.
    pub bcc: Vec<Person>,
    /// When it was sent (Unix time).
    pub time: i64,
    /// Its size in bytes.
    pub size: u64,
    /// How many files it has.
    pub files: u32,
    /// The folders and labels it is in.
    pub folders: Vec<FolderId>,
    /// What those are for.
    pub roles: Vec<Role>,
    /// Whether it is unread.
    pub unread: bool,
    /// Whether the user answered it.
    pub answered: bool,
    /// Whether the user forwarded it.
    pub forwarded: bool,
    /// Whether the user wrote it.
    pub own: bool,
    /// When it deletes itself (Unix time).
    pub expires: Option<i64>,
    /// Until when it is out of the inbox (Unix time).
    pub snoozed: Option<i64>,
    /// Why to be careful with it.
    pub warning: Option<Warning>,
}

impl Mail {
    /// Whether it is in the folder for this.
    #[must_use]
    pub fn is_in(&self, role: Role) -> bool {
        self.roles.contains(&role)
    }

    /// Whether it is a draft, which opens for writing.
    #[must_use]
    pub fn is_draft(&self) -> bool {
        self.is_in(Role::Drafts)
    }
}

/// Where to look for mails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    /// The folder that every account has for this.
    Role(Role),
    /// A folder or label of one account.
    Folder(FolderId),
}

/// Which mails to list. What is `None` doesn't matter.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a choice of its own")]
pub struct Query {
    /// Where.
    pub place: Where,
    /// These words in the subject or the people.
    pub words: Option<String>,
    /// From someone with this in the name or address.
    pub from: Option<String>,
    /// To someone with this in the name or address.
    pub to: Option<String>,
    /// These words in the subject.
    pub subject: Option<String>,
    /// From this time on (Unix time).
    pub begin: Option<i64>,
    /// Up to this time (Unix time).
    pub end: Option<i64>,
    /// To or from this address of the account.
    pub address: Option<AddressId>,
    /// From this newsletter.
    pub newsletter: Option<NewsletterId>,
    /// Only unread ones.
    pub unread: bool,
    /// Only ones with files.
    pub files: bool,
    /// Only starred ones.
    pub starred: bool,
    /// Oldest first.
    pub oldest_first: bool,
    /// The page, from 0.
    pub page: usize,
}

impl Query {
    /// Everything there.
    #[must_use]
    pub fn all(place: Where) -> Self {
        Self {
            place,
            words: None,
            from: None,
            to: None,
            subject: None,
            begin: None,
            end: None,
            address: None,
            newsletter: None,
            unread: false,
            files: false,
            starred: false,
            oldest_first: false,
            page: 0,
        }
    }

    /// Everything for this.
    #[must_use]
    pub fn role(role: Role) -> Self {
        Self::all(Where::Role(role))
    }
}

/// A page of mails.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// The mails.
    pub mails: Vec<Mail>,
    /// How many there are on all pages.
    pub total: usize,
    /// How many a full page has.
    pub page_size: usize,
}

/// What a mail says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    /// HTML as it came: only for [`crate::html::clean`].
    Html(String),
    /// Plain text.
    Plain(String),
    /// It can't be opened, and why.
    Locked(String),
}

/// A file of a mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailFile {
    /// Which one.
    pub id: FileId,
    /// Its name.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// The kind of content, such as `image/png`.
    pub media_type: String,
    /// How the text refers to it, for a picture in the text.
    pub content_id: Option<String>,
}

/// Whether the sender is certain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sender {
    /// Signed with a key that the user trusts.
    Trusted,
    /// Signed with a key that the service has for them.
    Verified,
    /// Signed, but not by them, or changed on the way.
    Wrong,
    /// Not signed.
    Unknown,
}

/// How to unsubscribe from a mailing list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsubscribing {
    /// The service or an email does it.
    Direct,
    /// On this web page.
    Page(String),
}

/// An open mail.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
pub struct OpenMail {
    /// What lists show too.
    pub mail: Mail,
    /// What it says.
    pub text: Text,
    /// Its files.
    pub files: Vec<MailFile>,
    /// Whether nobody could read it on the way.
    pub end_to_end: bool,
    /// Whether the service keeps it so that it can't read it itself.
    pub stored_encrypted: bool,
    /// Whether the sender is certain.
    pub sender: Sender,
    /// Where answers go.
    pub reply_to: Vec<Person>,
    /// How to unsubscribe, for a mailing list.
    pub unsubscribing: Option<Unsubscribing>,
    /// Whether the sender asks for a read receipt that wasn't sent yet.
    pub wants_receipt: bool,
    /// The headers as they came.
    pub header: String,
    /// Whether the text runs from right to left.
    pub right_to_left: bool,
}

impl OpenMail {
    /// How it was protected, in one line.
    #[must_use]
    pub fn protection(&self) -> &'static str {
        match (self.end_to_end, self.sender) {
            (_, Sender::Wrong) => {
                "The sender's signature is not right. Someone may have changed the mail."
            }
            (true, Sender::Trusted) => "End-to-end encrypted, sender verified with a key you trust",
            (true, Sender::Verified) => "End-to-end encrypted, sender verified",
            (true, Sender::Unknown) => "End-to-end encrypted, sender not verified",
            (false, Sender::Trusted | Sender::Verified) if self.stored_encrypted => {
                "Stored encrypted, sender verified"
            }
            (false, Sender::Unknown) if self.stored_encrypted => {
                "Stored encrypted, not end-to-end encrypted"
            }
            (false, Sender::Trusted | Sender::Verified) => {
                "Not end-to-end encrypted, sender verified"
            }
            (false, Sender::Unknown) => "Not end-to-end encrypted",
        }
    }
}

/// What to do with mails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Mark as read, or as unread.
    Read(bool),
    /// Star, or take the star away.
    Star(bool),
    /// Move there.
    Move(Where),
    /// Give a label, or take it away.
    Label(FolderId, bool),
    /// Delete for good.
    DeleteForever,
    /// Let them delete themselves at this time (Unix time), or not.
    Expire(Option<i64>),
}

/// What happened to each of several mails.
pub type Each = Vec<(MailId, Result<(), Problem>)>;

/// A mail as the user writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a choice of its own")]
pub struct Draft {
    /// The address it goes from.
    pub from: AddressId,
    /// Who it is to.
    pub to: Vec<Person>,
    /// Who gets a copy.
    pub cc: Vec<Person>,
    /// Who gets a copy without the others knowing.
    pub bcc: Vec<Person>,
    /// The subject.
    pub subject: String,
    /// The text.
    pub text: String,
    /// Whether the text is HTML.
    pub html: bool,
    /// Whether it asks for a read receipt.
    pub ask_receipt: bool,
    /// Whether the address's public key goes along.
    pub attach_key: bool,
    /// Whether the text runs from right to left.
    pub right_to_left: bool,
}

impl Draft {
    /// Everyone who gets it.
    pub fn everyone(&self) -> impl Iterator<Item = &Person> {
        self.to.iter().chain(&self.cc).chain(&self.bcc)
    }
}

/// How a mail came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Answers the sender.
    Reply,
    /// Answers everyone.
    ReplyAll,
    /// Goes to someone else.
    Forward,
}

/// The mail that a new one is started from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// Which mail.
    pub mail: MailId,
    /// How.
    pub how: Answer,
    /// Its files that go along.
    pub files: Vec<FileId>,
}

/// A draft at the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedDraft {
    /// Which mail it is now.
    pub id: MailId,
    /// Its files.
    pub files: Vec<MailFile>,
}

/// A file to add to a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFile {
    /// Its name.
    pub name: String,
    /// The kind of content.
    pub media_type: String,
    /// How the text refers to it, for a picture in the text.
    pub content_id: Option<String>,
    /// The content.
    pub content: Bytes,
}

/// How to send a mail.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sending {
    /// A password, and a hint, for readers whose mail can't be encrypted
    /// otherwise.
    pub password: Option<(String, String)>,
    /// When it goes out (Unix time), for later.
    pub at: Option<i64>,
    /// It deletes itself after this many seconds.
    pub expires_in: Option<u32>,
}

/// A mail that was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    /// Which one.
    pub id: MailId,
    /// How many seconds it can still be undone.
    pub undo_seconds: u32,
}

/// Who can read a mail on its way to someone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protection {
    /// Only they can: they are at the same service.
    SameService,
    /// Only they can: they use PGP.
    Pgp,
    /// Only who knows the password.
    Password,
    /// Their mail provider can.
    Open,
}

impl Protection {
    /// In words for the user.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::SameService => "end-to-end encrypted",
            Self::Pgp => "end-to-end encrypted with PGP",
            Self::Password => "encrypted with the password",
            Self::Open => "not end-to-end encrypted",
        }
    }
}

/// One of the account's addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// Which one.
    pub id: AddressId,
    /// The address.
    pub email: String,
    /// The name others see.
    pub name: String,
    /// The signature, as HTML.
    pub signature: String,
    /// What the service writes under it (HTML), unless the user turned it off.
    pub footer: String,
    /// Whether it can send.
    pub can_send: bool,
    /// The fingerprint of its key, for others to compare.
    pub fingerprint: String,
}

/// Someone in the contacts, by one of their addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    /// Who.
    pub person: Person,
    /// The names of the groups the address is in.
    pub groups: Vec<String>,
}

/// A newsletter that the account gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newsletter {
    /// Which one.
    pub id: NewsletterId,
    /// Its name.
    pub name: String,
    /// The sender's address.
    pub sender: String,
    /// How many mails of it there are.
    pub mails: usize,
    /// How many of them are unread.
    pub unread: usize,
    /// When the last one came, as the service writes it.
    pub last: String,
    /// When the user last read one (Unix time).
    pub last_read: Option<i64>,
    /// Whether the user unsubscribed.
    pub unsubscribed: bool,
}

/// What to do with a newsletter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewsletterChange {
    /// Unsubscribe. Answers with a page if only that can do it.
    Unsubscribe,
    /// Note that the user unsubscribed on that page.
    Unsubscribed,
    /// Sort its mails.
    Sort {
        /// Where they go; `None` leaves them.
        to: Option<Where>,
        /// Whether they are marked as read.
        read: bool,
        /// Those that are there.
        existing: bool,
        /// Those that will come.
        new: bool,
    },
    /// Take it off the list. Its mails stay.
    Forget,
}

/// A filter that sorts new mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// Which one.
    pub id: RuleId,
    /// Its name.
    pub name: String,
    /// Whether it works.
    pub on: bool,
}

/// What a new filter is like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFilter {
    /// Its name.
    pub name: String,
    /// What it looks for.
    pub conditions: Vec<Condition>,
    /// Whether all of it must be there, or any.
    pub all: bool,
    /// What it does.
    pub then: Then,
}

/// What happens to everything from a sender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Always to the inbox.
    Allow,
    /// Always to spam.
    Spam,
    /// Never comes at all.
    Block,
}

impl Verdict {
    /// Its name, for the user.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Allow => "Always to the inbox",
            Self::Spam => "Always to spam",
            Self::Block => "Blocked",
        }
    }
}

/// A rule for a sender.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenderRule {
    /// Which one.
    pub id: RuleId,
    /// The address or domain.
    pub sender: String,
    /// What happens.
    pub verdict: Verdict,
}

/// Where a setting belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Lists.
    Inbox,
    /// Reading.
    Reading,
    /// Writing.
    Writing,
    /// Encryption and keys.
    Encryption,
}

impl Group {
    /// Every group with its name.
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Inbox, "Inbox"),
        (Self::Reading, "Reading"),
        (Self::Writing, "Writing"),
        (Self::Encryption, "Encryption and keys"),
    ];
}

/// A setting of the account at the service, which its own apps use too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// Which one, for scripts.
    pub id: &'static str,
    /// Where it belongs.
    pub group: Group,
    /// Its name.
    pub name: &'static str,
    /// The values it can have, with words for the user. `on` and `off` for a
    /// switch.
    pub values: Vec<(&'static str, &'static str)>,
    /// The value now.
    pub value: String,
    /// Whether it needs a paid plan.
    pub paid: bool,
}

impl Setting {
    /// Whether it is on or off, and no choice.
    #[must_use]
    pub fn is_switch(&self) -> bool {
        self.values.iter().any(|(value, _)| *value == "on")
    }

    /// Whether it is on.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.value == "on"
    }
}

/// The mail of one account.
#[async_trait]
pub trait MailService: Send + Sync {
    /// The account's addresses, the default one first.
    async fn addresses(&self) -> Result<Vec<Address>, Problem>;
    /// Changes the name others see and the signature (HTML) of an address.
    async fn change_address(
        &self,
        id: &AddressId,
        name: &str,
        signature: &str,
    ) -> Result<(), Problem>;

    /// The folders and labels.
    async fn folders(&self) -> Result<Vec<Folder>, Problem>;
    /// Makes a folder or label.
    async fn create_folder(
        &self,
        kind: Kind,
        name: &str,
        parent: Option<&FolderId>,
    ) -> Result<FolderId, Problem>;
    /// Renames a folder or label.
    async fn rename_folder(&self, id: &FolderId, name: &str) -> Result<(), Problem>;
    /// Deletes a folder or label. Its mails stay.
    async fn delete_folder(&self, id: &FolderId) -> Result<(), Problem>;

    /// A page of mails.
    async fn list(&self, query: &Query) -> Result<Listed, Problem>;
    /// One mail, without its text.
    async fn mail(&self, id: &MailId) -> Result<Mail, Problem>;
    /// The mails that belong with this one and itself, oldest first.
    async fn conversation(&self, id: &ConversationId) -> Result<Vec<Mail>, Problem>;
    /// Opens a mail. It stays unread.
    async fn read(&self, id: &MailId) -> Result<OpenMail, Problem>;
    /// The content of a file.
    async fn file(&self, mail: &MailId, file: &FileId) -> Result<Bytes, Problem>;
    /// A picture from elsewhere, fetched so that its server doesn't see who
    /// looks at it.
    async fn picture(&self, url: &str) -> Result<Bytes, Problem>;
    /// The whole mail as a file for any mail program (`.eml`).
    async fn whole(&self, id: &MailId) -> Result<String, Problem>;

    /// Changes mails.
    async fn change(&self, mails: &[Mail], change: &Change) -> Result<Each, Problem>;
    /// Takes the conversation out of the inbox until this time (Unix time), or
    /// brings it back.
    async fn snooze(&self, id: &ConversationId, until: Option<i64>) -> Result<(), Problem>;
    /// Reports phishing to the service, which gets the mail's text for it, and
    /// moves the mail to spam.
    async fn report_phishing(&self, id: &MailId) -> Result<(), Problem>;
    /// Says that a warning is wrong.
    async fn mark_safe(&self, id: &MailId) -> Result<(), Problem>;
    /// Tells the sender that the mail was read.
    async fn send_receipt(&self, id: &MailId) -> Result<(), Problem>;
    /// Unsubscribes from the mailing list, for [`Unsubscribing::Direct`].
    async fn unsubscribe(&self, id: &MailId) -> Result<(), Problem>;

    /// Saves a new draft, or `known` again.
    async fn save_draft(
        &self,
        known: Option<&MailId>,
        draft: &Draft,
        origin: Option<&Origin>,
    ) -> Result<SavedDraft, Problem>;
    /// Opens a draft to go on writing.
    async fn open_draft(&self, id: &MailId) -> Result<(Draft, Vec<MailFile>), Problem>;
    /// Adds a file to a draft.
    async fn add_file(&self, draft: &MailId, file: NewFile) -> Result<MailFile, Problem>;
    /// Takes a file out of a draft.
    async fn remove_file(&self, draft: &MailId, file: &FileId) -> Result<(), Problem>;
    /// Deletes a draft for good.
    async fn discard_draft(&self, id: &MailId) -> Result<(), Problem>;
    /// Sends a draft with what it says now.
    async fn send(&self, id: &MailId, draft: &Draft, sending: &Sending) -> Result<Sent, Problem>;
    /// Makes a mail that hasn't gone out yet a draft again.
    async fn undo_send(&self, id: &MailId) -> Result<(), Problem>;
    /// Who could read a mail to this address.
    async fn protection(&self, email: &str, password: bool) -> Result<Protection, Problem>;

    /// Everyone in the contacts, those written to last first.
    async fn contacts(&self) -> Result<Vec<Contact>, Problem>;
    /// Makes a contact.
    async fn save_contact(&self, person: &Person) -> Result<(), Problem>;
    /// Uses only this key for the person from now on. Returns its fingerprint.
    async fn trust_key(&self, person: &Person, key: &str) -> Result<String, Problem>;

    /// The newsletters.
    async fn newsletters(&self) -> Result<Vec<Newsletter>, Problem>;
    /// Does something with a newsletter. A page in the answer is for the user
    /// to open.
    async fn change_newsletter(
        &self,
        id: &NewsletterId,
        change: &NewsletterChange,
    ) -> Result<Option<String>, Problem>;

    /// The filters.
    async fn filters(&self) -> Result<Vec<Filter>, Problem>;
    /// Makes a filter.
    async fn create_filter(&self, filter: &NewFilter) -> Result<(), Problem>;
    /// Turns a filter on or off.
    async fn switch_filter(&self, id: &RuleId, on: bool) -> Result<(), Problem>;
    /// Deletes a filter.
    async fn delete_filter(&self, id: &RuleId) -> Result<(), Problem>;
    /// The rules for senders.
    async fn sender_rules(&self) -> Result<Vec<SenderRule>, Problem>;
    /// Makes a rule for a sender.
    async fn set_sender(&self, email: &str, verdict: Verdict) -> Result<(), Problem>;
    /// Deletes a rule for a sender.
    async fn forget_sender(&self, id: &RuleId) -> Result<(), Problem>;

    /// The settings.
    async fn settings(&self) -> Result<Vec<Setting>, Problem>;
    /// Changes a setting to one of its values.
    async fn change_setting(&self, id: &str, value: &str) -> Result<(), Problem>;

    /// Whether anything changed since this was last asked.
    async fn changed(&self) -> Result<bool, Problem>;
    /// The mail's page at the service.
    fn web_page(&self, mail: &Mail) -> String;
}
