//! Proton Drive as a [`DriveService`].

mod index;
mod problem;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use async_trait::async_trait;
use proton_api::{ApiClient, EventId, EventType, LinkId, ShareId};
use proton_auth::AccountKeys;
use proton_drive::{Drive, DriveError, FileContent, Letter, Node, SharedWithMe};
use tokio::io::{AsyncRead, AsyncWrite};

use self::index::Index;
use crate::Problem;
use crate::search::fits;
use crate::service::{
    Access, Change as Changed, Changes, Computer, Content, DriveService, Each, Invitation, Invite,
    Item, ItemId, Kind, LinkSettings, Person, PublicLink, Role, SavedLink, Sharing, Storage,
    Version,
};

/// The page with an account's files.
pub(crate) const WEBSITE: &str = "https://drive.proton.me/";
/// The scope of the account's own files. Shared items have their share's ID.
const MINE: &str = "my";
/// How many recent files are shown.
const RECENT: usize = 100;
/// How many search results are shown.
const FOUND: usize = 200;

/// One Proton account's files.
pub struct Proton {
    mine: Arc<Drive>,
    shared: Mutex<HashMap<String, Arc<Drive>>>,
    index: Arc<Index>,
}

impl Proton {
    /// Opens the account's drive. The index for searching is kept in
    /// `index_file`, or only in memory.
    pub async fn open(
        api: Arc<ApiClient>,
        keys: &AccountKeys,
        client_uid: &str,
        index_file: Option<PathBuf>,
    ) -> Result<Self, Problem> {
        Ok(Self {
            mine: Arc::new(Drive::open(api, keys, client_uid).await?),
            shared: Mutex::default(),
            index: Arc::new(Index::new(index_file)),
        })
    }

    /// The tree an item is in.
    async fn drive(&self, scope: &str) -> Result<Arc<Drive>, Problem> {
        if scope == MINE {
            return Ok(Arc::clone(&self.mine));
        }
        if let Some(open) = self.opened(scope) {
            return Ok(open);
        }
        let listed = self.mine.shared_with_me().await?;
        let shared = listed.iter().find(|item| item.share_id.as_str() == scope);
        self.open_shared(shared.ok_or(Problem::GONE)?).await
    }

    fn opened(&self, scope: &str) -> Option<Arc<Drive>> {
        let shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        shared.get(scope).cloned()
    }

    async fn open_shared(&self, item: &SharedWithMe) -> Result<Arc<Drive>, Problem> {
        let scope = item.share_id.as_str();
        if let Some(open) = self.opened(scope) {
            return Ok(open);
        }
        let drive = Arc::new(self.mine.open_shared(item).await?);
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        shared.insert(scope.to_owned(), Arc::clone(&drive));
        Ok(drive)
    }

    async fn node(&self, id: &ItemId) -> Result<(Arc<Drive>, Node), Problem> {
        let drive = self.drive(&id.scope).await?;
        let link = LinkId::new(&*id.item);
        let mut listing = drive.load_nodes(std::slice::from_ref(&link)).await?;
        if let Some((_, error)) = listing.undecryptable.pop() {
            return Err(error.into());
        }
        let node = listing.nodes.pop().ok_or(Problem::GONE)?;
        Ok((drive, node))
    }

    /// The same change for items that may be in several trees.
    async fn each(&self, ids: &[ItemId], change: Change) -> Result<Each, Problem> {
        let mut scopes: Vec<(&str, Vec<LinkId>)> = Vec::new();
        for id in ids {
            let link = LinkId::new(&*id.item);
            match scopes.iter_mut().find(|(scope, _)| *scope == id.scope) {
                Some((_, links)) => links.push(link),
                None => scopes.push((&id.scope, vec![link])),
            }
        }
        let mut each = Vec::new();
        for (scope, links) in scopes {
            let drive = self.drive(scope).await?;
            if links.contains(&drive.root().link_id) {
                return Err(Problem::TopFolder);
            }
            let results = match change {
                Change::Trash => drive.trash(&links).await?,
                Change::Restore => drive.restore(&links).await?,
                Change::Delete => drive.delete_from_trash(&links).await?,
            };
            each.extend(results.into_iter().map(|result| {
                (
                    ItemId::new(scope, result.link_id.as_str()),
                    result.result.map_err(|error| in_scope(error, scope)),
                )
            }));
        }
        self.index.outdate();
        Ok(each)
    }
}

#[derive(Clone, Copy)]
enum Change {
    Trash,
    Restore,
    Delete,
}

/// The error with the tree of the item it names.
fn in_scope(error: DriveError, scope: &str) -> Problem {
    match error.into() {
        Problem::NameTaken { existing: Some(id) } => Problem::NameTaken {
            existing: Some(ItemId::new(scope, &id.item)),
        },
        other => other,
    }
}

fn link(id: &ItemId) -> LinkId {
    LinkId::new(&*id.item)
}

fn item(node: Node, scope: &str) -> Item {
    let revision = node.revision;
    let signed = node.name_verified.is_valid() && node.key_verified.is_valid();
    Item {
        id: ItemId::new(scope, node.link_id.as_str()),
        parent: node.parent_id.map(|id| ItemId::new(scope, id.as_str())),
        kind: match (node.node_type, node.mime_type.as_deref()) {
            (proton_drive::NodeType::Folder, _) => Kind::Folder,
            (_, Some("application/vnd.proton.doc")) => Kind::Document,
            (_, Some("application/vnd.proton.sheet")) => Kind::Spreadsheet,
            _ => Kind::File,
        },
        name: node.name,
        size: revision
            .as_ref()
            .map(|r| r.size.unwrap_or(r.encrypted_size)),
        changed: revision
            .as_ref()
            .and_then(|r| r.modification_time)
            .unwrap_or(node.modify_time),
        touched: node.modify_time,
        created: node.create_time,
        deleted: node.trash_time,
        shared: node.shared,
        version: revision.as_ref().map(|r| r.id.to_string()),
        media_type: node.mime_type,
        checksum: revision.as_ref().and_then(|r| r.sha1.clone()),
        has_thumbnail: revision.as_ref().is_some_and(|r| !r.thumbnails.is_empty()),
        verified: signed,
    }
}

fn items(nodes: Vec<Node>, scope: &str) -> Vec<Item> {
    nodes.into_iter().map(|node| item(node, scope)).collect()
}

/// Refuses names Proton's own apps refuse.
fn checked_name(name: &str) -> Result<&str, Problem> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.len() > 255 {
        return Err(Problem::BadName);
    }
    Ok(name)
}

impl From<Role> for proton_drive::Role {
    fn from(role: Role) -> Self {
        match role {
            Role::View => Self::Viewer,
            Role::Edit => Self::Editor,
            Role::Manage => Self::Admin,
        }
    }
}

impl From<proton_drive::Role> for Role {
    fn from(role: proton_drive::Role) -> Self {
        match role {
            proton_drive::Role::Viewer => Self::View,
            proton_drive::Role::Editor => Self::Edit,
            proton_drive::Role::Admin => Self::Manage,
        }
    }
}

fn public_link(link: proton_drive::SharedLink) -> PublicLink {
    PublicLink {
        url: link.url,
        role: link.role.into(),
        password: link.password,
        ends: link.expires,
        opened: link.opened,
    }
}

fn to_proton(person: &Person) -> proton_drive::Person {
    proton_drive::Person {
        id: person.id.clone(),
        email: person.email.clone(),
        role: person.role.into(),
        access: match person.access {
            Access::Has => proton_drive::Access::Member,
            Access::Invited => proton_drive::Access::Invited,
            Access::NeedsAccount => proton_drive::Access::NeedsAccount,
            Access::CanBeLetIn => proton_drive::Access::HasAccountNow,
        },
        invited_by: String::new(),
    }
}

/// Tells who follows a file in the app how far it is.
struct Way(Arc<dyn crate::OnItsWay>);

impl proton_drive::OnItsWay for Way {
    fn poll_may_go(&self, cx: &mut Context<'_>) -> Poll<()> {
        self.0.poll_may_go(cx)
    }

    fn received(&self, bytes: u64) {
        self.0.received(bytes);
    }
}

fn file_content(content: Content) -> FileContent<Box<dyn AsyncRead + Send + Unpin>> {
    FileContent {
        reader: content.reader,
        size: content.size,
        modified: content.modified,
        way: content.way.map(|way| Arc::new(Way(way)) as _),
    }
}

#[async_trait]
impl DriveService for Proton {
    fn top(&self) -> ItemId {
        ItemId::new(MINE, self.mine.root().link_id.as_str())
    }

    async fn item(&self, id: &ItemId) -> Result<Item, Problem> {
        let (_, node) = self.node(id).await?;
        Ok(item(node, &id.scope))
    }

    async fn list(&self, folder: &ItemId) -> Result<Vec<Item>, Problem> {
        let drive = self.drive(&folder.scope).await?;
        let listing = drive.list_folder(&link(folder)).await?;
        for (id, error) in &listing.undecryptable {
            tracing::warn!(link = %id, %error, "left out of the list");
        }
        Ok(items(listing.nodes, &folder.scope))
    }

    async fn changes(&self, since: Option<&str>) -> Result<Changes, Problem> {
        let (api, volume) = (self.mine.api(), self.mine.volume_id());
        let Some(since) = since else {
            return Ok(Changes {
                changes: Vec::new(),
                next: api.latest_volume_event(volume).await?.to_string(),
                everything: false,
            });
        };
        let mut told = Changes {
            changes: Vec::new(),
            next: since.to_owned(),
            everything: false,
        };
        loop {
            let page = api
                .volume_events(volume, &EventId::new(&*told.next))
                .await?;
            told.changes.extend(page.events.iter().map(|event| {
                Changed {
                    id: ItemId::new(MINE, event.link_id().as_str()),
                    parent: event
                        .parent_link_id()
                        .map(|id| ItemId::new(MINE, id.as_str())),
                    gone: event.is_trashed() || event.event_type == EventType::Delete,
                }
            }));
            told.next = page.event_id.to_string();
            told.everything |= page.refresh;
            if !page.more {
                break;
            }
        }
        if told.everything || !told.changes.is_empty() {
            self.index.outdate();
        }
        Ok(told)
    }

    async fn above(&self, id: &ItemId) -> Result<Vec<Item>, Problem> {
        let (_, node) = self.node(id).await?;
        let mut above = Vec::new();
        let mut next = node.parent_id;
        while let Some(parent) = next.take() {
            let parent = ItemId::new(&id.scope, parent.as_str());
            let (_, node) = self.node(&parent).await?;
            next.clone_from(&node.parent_id);
            above.push(item(node, &id.scope));
        }
        above.reverse();
        Ok(above)
    }

    async fn create_folder(&self, folder: &ItemId, name: &str) -> Result<Item, Problem> {
        let drive = self.drive(&folder.scope).await?;
        let made = drive
            .create_folder(&link(folder), checked_name(name)?)
            .await
            .map_err(|error| in_scope(error, &folder.scope))?;
        self.index.outdate();
        Ok(item(made, &folder.scope))
    }

    async fn rename(&self, id: &ItemId, name: &str) -> Result<(), Problem> {
        let name = checked_name(name)?;
        // Fresh keys: someone may have renamed or moved it since.
        let (drive, _) = self.node(id).await?;
        let renamed = drive.rename(&link(id), name).await;
        self.index.outdate();
        renamed.map_err(|error| in_scope(error, &id.scope))
    }

    async fn move_to(&self, ids: &[ItemId], folder: &ItemId) -> Result<Each, Problem> {
        let drive = self.drive(&folder.scope).await?;
        if ids.iter().any(|id| id.scope != folder.scope) {
            return Err(Problem::other(
                "It can't be moved between your files and shared files. Copy it instead."
                    .to_owned(),
            ));
        }
        // A folder can't go into itself or anything inside it.
        let mut path = self.above(folder).await?;
        path.push(self.item(folder).await?);
        if path.iter().any(|above| ids.contains(&above.id)) {
            return Err(Problem::other(
                "A folder can't be moved into itself.".to_owned(),
            ));
        }
        let links: Vec<LinkId> = ids.iter().map(link).collect();
        let results = drive.move_nodes(&links, &link(folder)).await?;
        self.index.outdate();
        Ok(results
            .into_iter()
            .map(|result| {
                (
                    ItemId::new(&folder.scope, result.link_id.as_str()),
                    result
                        .result
                        .map_err(|error| in_scope(error, &folder.scope)),
                )
            })
            .collect())
    }

    async fn copy_file(&self, id: &ItemId, folder: &ItemId, name: &str) -> Result<Item, Problem> {
        let from = self.drive(&id.scope).await?;
        let to = self.drive(&folder.scope).await?;
        let copy = from
            .copy_file_to(&link(id), &to, &link(folder), checked_name(name)?)
            .await
            .map_err(|error| in_scope(error, &folder.scope))?;
        self.index.outdate();
        Ok(item(copy, &folder.scope))
    }

    async fn trash(&self, ids: &[ItemId]) -> Result<Each, Problem> {
        self.each(ids, Change::Trash).await
    }

    async fn trashed(&self) -> Result<Vec<Item>, Problem> {
        let mut found = items(self.mine.trashed().await?.nodes, MINE);
        found.sort_by_key(|item| std::cmp::Reverse(item.deleted));
        Ok(found)
    }

    async fn restore(&self, ids: &[ItemId]) -> Result<Each, Problem> {
        self.each(ids, Change::Restore).await
    }

    async fn delete_forever(&self, ids: &[ItemId]) -> Result<Each, Problem> {
        self.each(ids, Change::Delete).await
    }

    async fn upload(&self, folder: &ItemId, name: &str, content: Content) -> Result<Item, Problem> {
        let drive = self.drive(&folder.scope).await?;
        let node = drive
            .upload_file(&link(folder), checked_name(name)?, file_content(content))
            .await
            .map_err(|error| in_scope(error, &folder.scope))?;
        self.index.outdate();
        Ok(item(node, &folder.scope))
    }

    async fn upload_version(&self, id: &ItemId, content: Content) -> Result<(), Problem> {
        let (drive, node) = self.node(id).await?;
        let current = node.revision.ok_or(Problem::NotAFile)?;
        drive
            .upload_revision(&link(id), &current.id, file_content(content))
            .await?;
        self.index.outdate();
        Ok(())
    }

    async fn download(
        &self,
        id: &ItemId,
        version: Option<&str>,
        out: &mut (dyn AsyncWrite + Send + Unpin),
    ) -> Result<(), Problem> {
        let (drive, mut node) = self.node(id).await?;
        if node.is_proton_doc() {
            return Err(Problem::OnlyInBrowser);
        }
        if let Some(version) = version {
            let versions = drive.versions(&node.link_id).await?;
            let wanted = versions
                .into_iter()
                .find(|v| v.revision.id.as_str() == version);
            node.revision = Some(wanted.ok_or(Problem::GONE)?.revision);
        }
        let mut out = out;
        let written = drive.download(&node, &mut out).await?;
        if !written.verification.is_valid() {
            // As Proton's own apps: the content matches its checksums, but
            // nothing proves who uploaded it.
            tracing::warn!(link = %node.link_id, "nothing proves who uploaded a downloaded file");
        }
        Ok(())
    }

    async fn thumbnail(&self, id: &ItemId) -> Result<Option<Vec<u8>>, Problem> {
        let (drive, node) = self.node(id).await?;
        Ok(drive.thumbnail(&node).await?)
    }

    async fn versions(&self, id: &ItemId) -> Result<Vec<Version>, Problem> {
        let drive = self.drive(&id.scope).await?;
        let listed = drive.versions(&link(id)).await?;
        Ok(listed
            .into_iter()
            .map(|version| Version {
                id: version.revision.id.as_str().to_owned(),
                current: version.current,
                uploaded: version.create_time,
                size: version.revision.size,
            })
            .collect())
    }

    async fn restore_version(&self, id: &ItemId, version: &str) -> Result<(), Problem> {
        let drive = self.drive(&id.scope).await?;
        drive
            .restore_version(&link(id), &proton_api::RevisionId::new(version))
            .await?;
        self.index.outdate();
        Ok(())
    }

    async fn computers(&self) -> Result<Vec<Computer>, Problem> {
        let listed = self.mine.computers().await?;
        Ok(listed
            .into_iter()
            .map(|computer| Computer {
                id: computer.id,
                name: computer.name,
                folder: ItemId::new(MINE, computer.root.as_str()),
                synced: computer.last_sync,
            })
            .collect())
    }

    async fn rename_computer(&self, id: &str, name: &str) -> Result<(), Problem> {
        let name = checked_name(name)?;
        let listed = self.mine.computers().await?;
        let computer = listed.iter().find(|c| c.id == id).ok_or(Problem::GONE)?;
        Ok(self.mine.rename_computer(computer, name).await?)
    }

    async fn remove_computer(&self, id: &str) -> Result<(), Problem> {
        let listed = self.mine.computers().await?;
        let computer = listed.iter().find(|c| c.id == id).ok_or(Problem::GONE)?;
        self.mine.remove_computer(computer).await?;
        self.index.outdate();
        Ok(())
    }

    async fn shared_by_me(&self) -> Result<Vec<Item>, Problem> {
        let listed = self.mine.shared_by_me().await?.nodes;
        let mut listed = items(listed, MINE);
        listed.retain(|item| item.deleted.is_none());
        Ok(listed)
    }

    async fn shared_with_me(&self) -> Result<Vec<Item>, Problem> {
        let mut listed = Vec::new();
        for shared in self.mine.shared_with_me().await? {
            match self.open_shared(&shared).await {
                Ok(drive) => {
                    listed.push(item(drive.root().clone(), shared.share_id.as_str()));
                }
                // Nothing else will open either.
                Err(
                    problem @ Problem::Common(
                        app_core::Problem::Offline(_) | app_core::Problem::Account(_),
                    ),
                ) => return Err(problem),
                Err(problem) => tracing::warn!(%problem, "can't open a shared item"),
            }
        }
        Ok(listed)
    }

    async fn sharing(&self, id: &ItemId) -> Result<Sharing, Problem> {
        let drive = self.drive(&id.scope).await?;
        let sharing = drive.sharing(&link(id)).await?;
        Ok(Sharing {
            people: sharing
                .people
                .into_iter()
                .map(|person| Person {
                    id: person.id,
                    email: person.email,
                    role: person.role.into(),
                    access: match person.access {
                        proton_drive::Access::Member => Access::Has,
                        proton_drive::Access::Invited => Access::Invited,
                        proton_drive::Access::NeedsAccount => Access::NeedsAccount,
                        proton_drive::Access::HasAccountNow => Access::CanBeLetIn,
                    },
                })
                .collect(),
            link: sharing.link.map(public_link),
        })
    }

    async fn invite(&self, id: &ItemId, invite: &Invite) -> Result<(), Problem> {
        let email = invite.email.trim();
        let parts = email.split_once('@');
        if !parts.is_some_and(|(name, place)| !name.is_empty() && place.contains('.'))
            || email.contains(char::is_whitespace)
        {
            return Err(Problem::BadEmail);
        }
        let message = invite.message.as_deref().map(str::trim);
        let letter = Letter {
            message: message.filter(|message| !message.is_empty()),
            names_item: invite.names_item,
        };
        let drive = self.drive(&id.scope).await?;
        Ok(drive
            .invite(&link(id), email, invite.role.into(), letter)
            .await?)
    }

    async fn let_in(&self, id: &ItemId, person: &Person) -> Result<(), Problem> {
        let drive = self.drive(&id.scope).await?;
        Ok(drive
            .complete_invitation(&link(id), &to_proton(person))
            .await?)
    }

    async fn set_role(&self, id: &ItemId, person: &Person, role: Role) -> Result<(), Problem> {
        let drive = self.drive(&id.scope).await?;
        Ok(drive
            .set_role(&link(id), &to_proton(person), role.into())
            .await?)
    }

    async fn invite_again(&self, id: &ItemId, person: &Person) -> Result<(), Problem> {
        let drive = self.drive(&id.scope).await?;
        Ok(drive
            .resend_invitation(&link(id), &to_proton(person))
            .await?)
    }

    async fn remove_person(&self, id: &ItemId, person: &Person) -> Result<(), Problem> {
        let drive = self.drive(&id.scope).await?;
        Ok(drive.remove_person(&link(id), &to_proton(person)).await?)
    }

    async fn set_link(&self, id: &ItemId, settings: &LinkSettings) -> Result<PublicLink, Problem> {
        let drive = self.drive(&id.scope).await?;
        let settings = proton_drive::LinkSettings {
            role: settings.role.into(),
            password: settings.password.clone(),
            expires: settings.ends,
        };
        Ok(public_link(drive.set_link(&link(id), &settings).await?))
    }

    async fn remove_link(&self, id: &ItemId) -> Result<(), Problem> {
        let drive = self.drive(&id.scope).await?;
        Ok(drive.remove_link(&link(id)).await?)
    }

    async fn stop_sharing(&self, id: &ItemId) -> Result<(), Problem> {
        let drive = self.drive(&id.scope).await?;
        Ok(drive.stop_sharing(&link(id)).await?)
    }

    async fn leave(&self, id: &ItemId) -> Result<(), Problem> {
        if id.scope == MINE {
            return Err(Problem::GONE);
        }
        self.drive(&id.scope).await?.leave().await?;
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        shared.remove(&id.scope);
        Ok(())
    }

    async fn invitations(&self) -> Result<Vec<Invitation>, Problem> {
        let received = self.mine.received_invitations().await?;
        Ok(received
            .into_iter()
            .map(|invitation| Invitation {
                verified: invitation.verification.is_valid(),
                id: invitation.id,
                name: invitation.name,
                is_folder: invitation.is_folder,
                from: invitation.invited_by,
                role: invitation.role.into(),
                sent: invitation.sent,
            })
            .collect())
    }

    async fn answer_invitation(&self, id: &str, accept: bool) -> Result<(), Problem> {
        if accept {
            self.mine.accept_invitation(id).await?;
        } else {
            self.mine.decline_invitation(id).await?;
        }
        Ok(())
    }

    async fn saved_links(&self) -> Result<Vec<SavedLink>, Problem> {
        let saved = self.mine.saved_links().await?;
        Ok(saved
            .into_iter()
            .map(|link| SavedLink {
                id: link.token,
                name: link.name,
                is_folder: link.is_folder,
                url: link.url,
                password: link.password,
            })
            .collect())
    }

    async fn remove_saved_link(&self, id: &str) -> Result<(), Problem> {
        Ok(self.mine.remove_saved_link(id).await?)
    }

    async fn storage(&self) -> Result<Storage, Problem> {
        let space = self.mine.api().user().await?.space();
        Ok(Storage {
            files: space.drive_used,
            used: space.account_used,
            total: space.account_max,
        })
    }

    async fn search(&self, text: &str) -> Result<Vec<Item>, Problem> {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let found = self.index.read(&self.mine, move |nodes| {
            let mut found: Vec<(u8, Node)> = nodes
                .filter_map(|node| Some((fits(&node.name, &words)?, node.clone())))
                .collect();
            found.sort_by(|(a, one), (b, two)| {
                a.cmp(b)
                    .then_with(|| one.name.to_lowercase().cmp(&two.name.to_lowercase()))
            });
            found.truncate(FOUND);
            found.into_iter().map(|(_, node)| node).collect()
        });
        Ok(items(found.await?, MINE))
    }

    async fn recent(&self) -> Result<Vec<Item>, Problem> {
        let recent = self.index.read(&self.mine, |nodes| {
            let mut files: Vec<&Node> = nodes.filter(|node| !node.is_folder()).collect();
            files.sort_by_key(|node| std::cmp::Reverse(node.modify_time));
            files.into_iter().take(RECENT).cloned().collect()
        });
        Ok(items(recent.await?, MINE))
    }

    fn names_read(&self) -> Option<usize> {
        self.index.names_read()
    }

    fn web_page(&self, item: &Item) -> Option<String> {
        let share: &ShareId = if item.id.scope == MINE {
            self.mine.share_id()
        } else {
            &ShareId::new(&*item.id.scope)
        };
        let volume = if item.id.scope == MINE {
            self.mine.volume_id().clone()
        } else {
            self.opened(&item.id.scope)?.volume_id().clone()
        };
        let id = &item.id.item;
        Some(match item.kind {
            Kind::Document | Kind::Spreadsheet => {
                let kind = if item.kind == Kind::Document {
                    "doc"
                } else {
                    "sheet"
                };
                format!(
                    "https://docs.proton.me/doc?type={kind}&mode=open&volumeId={volume}&linkId={id}"
                )
            }
            Kind::Folder => format!("https://drive.proton.me/{share}/folder/{id}"),
            Kind::File => format!("https://drive.proton.me/{share}/file/{id}"),
        })
    }
}
