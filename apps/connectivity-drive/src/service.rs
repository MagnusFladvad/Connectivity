//! What Drive needs from a service, without a word about which one.
//! `services.rs` lists the ones there are.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::SystemTime;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::Problem;

/// An item in one account. The service decides what it means; it is stable, and
/// holds no name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId {
    /// The tree it is in: the account's own files, or something shared with it.
    pub(crate) scope: String,
    /// The item in that tree.
    pub(crate) item: String,
}

impl ItemId {
    pub(crate) fn new(scope: &str, item: &str) -> Self {
        Self {
            scope: scope.to_owned(),
            item: item.to_owned(),
        }
    }

    /// Whether they are in the same tree: only then can one move to the other.
    pub(crate) fn is_near(&self, other: &Self) -> bool {
        self.scope == other.scope
    }
}

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.scope, self.item)
    }
}

impl FromStr for ItemId {
    type Err = Problem;

    fn from_str(text: &str) -> Result<Self, Problem> {
        match text.split_once('/') {
            Some((scope, item)) if !scope.is_empty() && !item.is_empty() => {
                Ok(Self::new(scope, item))
            }
            _ => Err(Problem::GONE),
        }
    }
}

/// What an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder.
    Folder,
    /// A file.
    File,
    /// A text document that exists only at the service.
    Document,
    /// A spreadsheet that exists only at the service.
    Spreadsheet,
}

/// A file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Which one.
    pub id: ItemId,
    /// The folder it is in; `None` for a top folder.
    pub parent: Option<ItemId>,
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// Its size in bytes, for files.
    pub size: Option<u64>,
    /// When its content changed (Unix time).
    pub changed: i64,
    /// When anything about it last changed at the service, such as its content
    /// or its name (Unix time). A file from long ago that was uploaded now is
    /// new here.
    pub touched: i64,
    /// When it was made at the service (Unix time).
    pub created: i64,
    /// When it was deleted (Unix time), if it is in the trash.
    pub deleted: Option<i64>,
    /// Whether it is shared by link or with people.
    pub shared: bool,
    /// Which content it has now, for files: another one after each change of
    /// it. `None` if the service doesn't tell.
    pub version: Option<String>,
    /// The kind of content, such as `image/png`.
    pub media_type: Option<String>,
    /// The SHA-1 checksum of its content, if the uploader stored one.
    pub checksum: Option<String>,
    /// Whether it has a small picture ([`DriveService::thumbnail`]).
    pub has_thumbnail: bool,
    /// Whether the signatures prove who made it.
    pub verified: bool,
}

impl Item {
    /// Whether it is a folder.
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.kind == Kind::Folder
    }
}

/// Follows a file on its way to the service, and can hold it back.
pub trait OnItsWay: Send + Sync {
    /// Ready when more may be sent; else wakes the task then.
    fn poll_may_go(&self, cx: &mut Context<'_>) -> Poll<()>;
    /// The service has received this many more bytes. A service that can't tell
    /// says nothing.
    fn received(&self, bytes: u64);
}

/// A file's content on its way to the service.
pub struct Content {
    /// The bytes.
    pub reader: Box<dyn AsyncRead + Send + Unpin>,
    /// How many there are.
    pub size: u64,
    /// When the file changed last.
    pub modified: SystemTime,
    /// Who follows it.
    pub way: Option<Arc<dyn OnItsWay>>,
}

/// One version of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// Which one.
    pub id: String,
    /// Whether the file holds it now.
    pub current: bool,
    /// When it was uploaded (Unix time).
    pub uploaded: i64,
    /// Its size.
    pub size: Option<u64>,
}

/// A computer whose folders are in the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    /// Which one.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The folder that holds its folders.
    pub folder: ItemId,
    /// When it last synced (Unix time).
    pub synced: Option<i64>,
}

/// What someone may do with a shared item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// See and download.
    View,
    /// Also change.
    Edit,
    /// Also share.
    Manage,
}

/// How far someone's access has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// They can open the item.
    Has,
    /// They were invited and haven't accepted. Not every service tells the
    /// owner if they declined.
    Invited,
    /// They were invited but have no account at the service yet.
    NeedsAccount,
    /// They made an account since: the owner can let them in now.
    CanBeLetIn,
}

/// Someone an item is shared with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// Their access.
    pub id: String,
    /// Their address.
    pub email: String,
    /// What they may do.
    pub role: Role,
    /// How far their access has come.
    pub access: Access,
}

/// A link that anyone can open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicLink {
    /// The address.
    pub url: String,
    /// What visitors may do.
    pub role: Role,
    /// A password they must type.
    pub password: Option<String>,
    /// When it stops working (Unix time).
    pub ends: Option<i64>,
    /// How often it was opened.
    pub opened: u64,
}

/// What a link should be like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSettings {
    /// What visitors may do.
    pub role: Role,
    /// A password they must type.
    pub password: Option<String>,
    /// When it stops working (Unix time).
    pub ends: Option<i64>,
}

/// Who can open an item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sharing {
    /// The people.
    pub people: Vec<Person>,
    /// The link, if there is one.
    pub link: Option<PublicLink>,
}

/// An invitation to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    /// Whom to invite.
    pub email: String,
    /// What they may do.
    pub role: Role,
    /// A message for the email. The service can read it.
    pub message: Option<String>,
    /// Whether the email has the item's name. The service can then read it.
    pub names_item: bool,
}

/// An invitation to the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    /// Which one.
    pub id: String,
    /// The item's name.
    pub name: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// Who invited.
    pub from: String,
    /// Whether a signature proves that.
    pub verified: bool,
    /// What the account may do once it accepts.
    pub role: Role,
    /// When it was sent (Unix time).
    pub sent: i64,
}

/// Someone else's link that the account saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedLink {
    /// Which one.
    pub id: String,
    /// The item's name.
    pub name: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// The address.
    pub url: String,
    /// The password to type.
    pub password: Option<String>,
}

/// How full an account is, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Storage {
    /// Used by files.
    pub files: u64,
    /// Used by everything in the account.
    pub used: u64,
    /// All there is.
    pub total: u64,
}

/// Something that changed at the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// What.
    pub id: ItemId,
    /// The folder it is in now, if the service said.
    pub parent: Option<ItemId>,
    /// Whether it is deleted, or in the trash.
    pub gone: bool,
}

/// What changed since some time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    /// The changes, oldest first.
    pub changes: Vec<Change>,
    /// Where to go on from the next time.
    pub next: String,
    /// Too much changed to tell: everything must be read again.
    pub everything: bool,
}

/// What happened to each of several items.
pub type Each = Vec<(ItemId, Result<(), Problem>)>;

/// The files of one account.
#[async_trait]
pub trait DriveService: Send + Sync {
    /// The folder "My files".
    fn top(&self) -> ItemId;

    /// One item, as it is now.
    async fn item(&self, id: &ItemId) -> Result<Item, Problem>;

    /// What is in a folder, in no order.
    async fn list(&self, folder: &ItemId) -> Result<Vec<Item>, Problem>;

    /// What changed in the account's own files `since` the `next` of an earlier
    /// answer. Without it, only where to start from. It tells nothing of what
    /// others share.
    async fn changes(&self, since: Option<&str>) -> Result<Changes, Problem>;

    /// The folders above an item, from the top.
    async fn above(&self, id: &ItemId) -> Result<Vec<Item>, Problem>;

    /// Makes a folder.
    async fn create_folder(&self, folder: &ItemId, name: &str) -> Result<Item, Problem>;

    /// Gives an item another name.
    async fn rename(&self, id: &ItemId, name: &str) -> Result<(), Problem>;

    /// Moves items to another folder.
    async fn move_to(&self, ids: &[ItemId], folder: &ItemId) -> Result<Each, Problem>;

    /// Copies a file into a folder, without downloading it.
    async fn copy_file(&self, id: &ItemId, folder: &ItemId, name: &str) -> Result<Item, Problem>;

    /// Moves items to the trash.
    async fn trash(&self, ids: &[ItemId]) -> Result<Each, Problem>;

    /// What is in the trash, the latest deleted first.
    async fn trashed(&self) -> Result<Vec<Item>, Problem>;

    /// Puts items back where they were.
    async fn restore(&self, ids: &[ItemId]) -> Result<Each, Problem>;

    /// Deletes items in the trash for good. Never more than the ones named.
    async fn delete_forever(&self, ids: &[ItemId]) -> Result<Each, Problem>;

    /// Uploads a new file.
    async fn upload(&self, folder: &ItemId, name: &str, content: Content) -> Result<Item, Problem>;

    /// Uploads a new version of a file. The old one is kept as a version.
    async fn upload_version(&self, id: &ItemId, content: Content) -> Result<(), Problem>;

    /// Writes a file's content, or that of an older version, to `out`. An error
    /// means that `out` must not be used.
    async fn download(
        &self,
        id: &ItemId,
        version: Option<&str>,
        out: &mut (dyn AsyncWrite + Send + Unpin),
    ) -> Result<(), Problem>;

    /// A small picture of a file, if it has one.
    async fn thumbnail(&self, id: &ItemId) -> Result<Option<Vec<u8>>, Problem>;

    /// The versions of a file, newest first.
    async fn versions(&self, id: &ItemId) -> Result<Vec<Version>, Problem>;

    /// Makes an older version the current one.
    async fn restore_version(&self, id: &ItemId, version: &str) -> Result<(), Problem>;

    /// The computers that sync to the account.
    async fn computers(&self) -> Result<Vec<Computer>, Problem>;

    /// Gives a computer another name.
    async fn rename_computer(&self, id: &str, name: &str) -> Result<(), Problem>;

    /// Removes a computer and the copies of its folders, for good.
    async fn remove_computer(&self, id: &str) -> Result<(), Problem>;

    /// The items the account shares.
    async fn shared_by_me(&self) -> Result<Vec<Item>, Problem>;

    /// The items others share with the account.
    async fn shared_with_me(&self) -> Result<Vec<Item>, Problem>;

    /// Who can open an item.
    async fn sharing(&self, id: &ItemId) -> Result<Sharing, Problem>;

    /// Invites someone to an item.
    async fn invite(&self, id: &ItemId, invite: &Invite) -> Result<(), Problem>;

    /// Lets in someone who made an account after they were invited.
    async fn let_in(&self, id: &ItemId, person: &Person) -> Result<(), Problem>;

    /// Changes what someone may do.
    async fn set_role(&self, id: &ItemId, person: &Person, role: Role) -> Result<(), Problem>;

    /// Sends someone's invitation again.
    async fn invite_again(&self, id: &ItemId, person: &Person) -> Result<(), Problem>;

    /// Ends someone's access.
    async fn remove_person(&self, id: &ItemId, person: &Person) -> Result<(), Problem>;

    /// Makes a public link, or changes the one there is.
    async fn set_link(&self, id: &ItemId, settings: &LinkSettings) -> Result<PublicLink, Problem>;

    /// Removes the public link.
    async fn remove_link(&self, id: &ItemId) -> Result<(), Problem>;

    /// Ends everyone's access and removes the link.
    async fn stop_sharing(&self, id: &ItemId) -> Result<(), Problem>;

    /// Gives up something someone shares with the account.
    async fn leave(&self, id: &ItemId) -> Result<(), Problem>;

    /// The invitations to the account.
    async fn invitations(&self) -> Result<Vec<Invitation>, Problem>;

    /// Accepts or declines an invitation.
    async fn answer_invitation(&self, id: &str, accept: bool) -> Result<(), Problem>;

    /// The links the account saved.
    async fn saved_links(&self) -> Result<Vec<SavedLink>, Problem>;

    /// Forgets a saved link.
    async fn remove_saved_link(&self, id: &str) -> Result<(), Problem>;

    /// How full the account is.
    async fn storage(&self) -> Result<Storage, Problem>;

    /// Files and folders whose name has every word of `text`, best first.
    async fn search(&self, text: &str) -> Result<Vec<Item>, Problem>;

    /// The files that changed last, newest first.
    async fn recent(&self) -> Result<Vec<Item>, Problem>;

    /// How many names are read so far, while a search or the recent files wait
    /// until all of them are.
    fn names_read(&self) -> Option<usize>;

    /// The item's page at the service.
    fn web_page(&self, item: &Item) -> Option<String>;
}
