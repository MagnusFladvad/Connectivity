//! What one mount shows, and how programs change it.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fuser::{Errno, FileAttr, FileType, INodeNo};

use super::drafts::{Draft, Spot, is_for_a_moment};
use super::files::Handle;
use super::lock;
use super::nodes::{Node, Nodes, Shown, TOP, What};
use super::world::{FRESH, Folder, World};
use crate::files::local_name;
use crate::{Item, Kind, Problem, Storage};

pub(super) struct Tree {
    pub(super) world: Arc<World>,
    /// Which mount this is.
    pub(super) id: u64,
    owner: (u32, u32),
    started: SystemTime,
    nodes: Mutex<Nodes>,
    pub(super) handles: Mutex<HashMap<u64, Arc<Handle>>>,
}

/// What a program is told. The log tells the reason, without names.
pub(super) fn refusal(problem: &Problem) -> Errno {
    match problem {
        Problem::Common(app_core::Problem::Gone) => Errno::ENOENT,
        Problem::NotAFolder => Errno::ENOTDIR,
        Problem::NotAFile => Errno::EISDIR,
        Problem::NameTaken { .. } => Errno::EEXIST,
        Problem::BadName => Errno::EINVAL,
        Problem::Common(app_core::Problem::Full) => Errno::ENOSPC,
        Problem::Common(app_core::Problem::Offline(_)) => Errno::EHOSTUNREACH,
        _ => {
            tracing::warn!(%problem, "can't answer a program");
            Errno::EIO
        }
    }
}

impl Tree {
    pub(super) fn new(world: Arc<World>, what: What) -> Self {
        let id = world.next.fetch_add(1, Ordering::Relaxed);
        let user = (nix::unistd::getuid(), nix::unistd::getgid());
        Self {
            world,
            id,
            owner: (user.0.as_raw(), user.1.as_raw()),
            started: SystemTime::now(),
            nodes: Mutex::new(Nodes {
                all: HashMap::from([(TOP, Node::new(String::new(), what))]),
                next: TOP + 1,
            }),
            handles: Mutex::default(),
        }
    }

    /// What has this number, and whether it is gone.
    pub(super) fn what(&self, number: u64) -> Option<(What, bool)> {
        let nodes = lock(&self.nodes);
        let node = nodes.all.get(&number)?;
        Some((node.what.clone(), node.gone))
    }

    pub(super) fn file(&self, number: u64) -> Result<(Shown, bool), Errno> {
        match self.what(number) {
            Some((What::File(shown), gone)) => Ok((*shown, gone)),
            Some(_) => Err(Errno::EISDIR),
            None => Err(Errno::ENOENT),
        }
    }

    pub(super) fn making(&self, number: u64) -> Option<Arc<tokio::sync::Mutex<()>>> {
        let nodes = lock(&self.nodes);
        Some(Arc::clone(&nodes.all.get(&number)?.making))
    }

    /// The system doesn't know the number any more.
    pub(super) fn forget(&self, number: u64) {
        let mut nodes = lock(&self.nodes);
        if number != TOP && nodes.all.get(&number).is_some_and(|node| node.gone) {
            nodes.all.remove(&number);
        }
    }

    /// The draft that is shown in place of what the service has.
    pub(super) fn draft(&self, number: u64) -> Option<Arc<Draft>> {
        match self.what(number)? {
            (What::File(shown), false) => self.world.drafts.at(&shown.spot),
            _ => None,
        }
    }

    pub(super) fn attributes(&self, number: u64) -> Result<FileAttr, Errno> {
        let (what, _) = self.what(number).ok_or(Errno::ENOENT)?;
        let (item, size) = match &what {
            What::Accounts => (None, None),
            What::Folder(_, item) => (item.as_deref(), None),
            What::File(shown) => {
                if let Some(about) = self.draft(number).and_then(|draft| draft.about()) {
                    return Ok(self.written(number, &about));
                }
                let item = shown.item.as_ref();
                let size = item.and_then(|item| self.world.size(&shown.spot.folder.0, item));
                (item, Some(size.unwrap_or(0)))
            }
        };
        let changed = item.and_then(|item| u64::try_from(item.changed).ok());
        let changed = changed.map_or(self.started, |changed| {
            UNIX_EPOCH + Duration::from_secs(changed)
        });
        Ok(self.attribute(number, size, changed))
    }

    /// The attributes of a file that is here.
    pub(super) fn written(&self, number: u64, about: &std::fs::Metadata) -> FileAttr {
        let changed = about.modified().unwrap_or(self.started);
        self.attribute(number, Some(about.len()), changed)
    }

    /// As files should be where they are copied to. Only the user comes here.
    fn attribute(&self, number: u64, size: Option<u64>, changed: SystemTime) -> FileAttr {
        FileAttr {
            ino: INodeNo(number),
            size: size.unwrap_or(0),
            blocks: size.unwrap_or(0).div_ceil(512),
            atime: changed,
            mtime: changed,
            ctime: changed,
            crtime: changed,
            kind: if size.is_some() {
                FileType::RegularFile
            } else {
                FileType::Directory
            },
            perm: if size.is_some() { 0o644 } else { 0o755 },
            nlink: 1,
            uid: self.owner.0,
            gid: self.owner.1,
            rdev: 0,
            blksize: 4096,
            flags: 0,
        }
    }

    /// Where a folder is at the service.
    async fn folder(&self, number: u64) -> Result<Folder, Errno> {
        match self.what(number) {
            Some((What::Folder(account, Some(item)), _)) => Ok((account, item.id)),
            Some((What::Folder(account, None), _)) => {
                let files = self.world.files(&account).await;
                let top = files.map_err(|problem| refusal(&problem))?.top();
                Ok((account, top))
            }
            Some((What::Accounts, _)) => Err(Errno::EPERM),
            Some((What::File(_), _)) => Err(Errno::ENOTDIR),
            None => Err(Errno::ENOENT),
        }
    }

    /// Reads a folder if it was not read within `age`.
    async fn look(&self, number: u64, age: Duration) -> Result<(), Errno> {
        if let Some((What::Accounts, _)) = self.what(number) {
            let accounts = self.world.accounts().await;
            let accounts = accounts.map_err(|problem| refusal(&problem))?;
            lock(&self.nodes).update_accounts(&accounts);
            return Ok(());
        }
        let folder = self.folder(number).await?;
        let listing = self.world.list(&folder, age).await;
        let mut listing = listing.map_err(|problem| refusal(&problem))?;
        let mut nodes = lock(&self.nodes);
        // The latest counts, also if it came while this waited for its turn. The
        // drafts are read first: one goes only when the listing has its file.
        let drafts = self.world.drafts.names(&folder);
        if let Some(latest) = self.world.listed(&folder) {
            listing = latest;
        }
        nodes.update(number, &folder, &listing, drafts);
        Ok(())
    }

    /// Reads again what a file is that is mounted by itself.
    pub(super) async fn look_at_top(&self) {
        let Ok((shown, _)) = self.file(TOP) else {
            return;
        };
        let Some(id) = shown.item.map(|item| item.id) else {
            return;
        };
        let folder = &shown.spot.folder;
        let listing = self.world.list(folder, FRESH).await;
        let Ok(listing) = listing else { return };
        let same = |item: &&Item| item.name == shown.spot.name;
        let count = listing.items.iter().filter(same).count();
        // One that somebody deleted goes on as it was. Its name is free again.
        if let Some(item) = listing.items.iter().find(|item| item.id == id)
            && let Some(Node {
                what: What::File(shown),
                ..
            }) = lock(&self.nodes).all.get_mut(&TOP)
        {
            shown.may_change = (count == 1 || item.name != shown.spot.name)
                && local_name(&item.name) == item.name
                && item.parent.is_some();
            // What is written goes where the file was when that began.
            if self.world.drafts.at(&shown.spot).is_none() {
                shown.spot.name.clone_from(&item.name);
            }
            shown.item = Some(item.clone());
        }
    }

    fn known(&self, folder: u64, name: &str) -> Option<u64> {
        let nodes = lock(&self.nodes);
        nodes.all.get(&folder)?.inside.get(name).copied()
    }

    pub(super) async fn find(&self, folder: u64, name: &OsStr) -> Result<u64, Errno> {
        self.look(folder, FRESH).await?;
        let name = name.to_str().ok_or(Errno::ENOENT)?;
        self.known(folder, name).ok_or(Errno::ENOENT)
    }

    /// What is in a folder, by number.
    pub(super) async fn inside(
        &self,
        folder: u64,
        is_first: bool,
    ) -> Result<Vec<(u64, String, FileType)>, Errno> {
        // Only the first part of a long list asks: nothing moves in the middle.
        if is_first {
            self.look(folder, FRESH).await?;
        }
        let nodes = lock(&self.nodes);
        let inside = nodes.inside(folder).into_iter().map(|(number, node)| {
            let kind = match node.what {
                What::File(_) => FileType::RegularFile,
                _ => FileType::Directory,
            };
            (number, node.name.clone(), kind)
        });
        let mut inside: Vec<_> = inside.collect();
        inside.sort_by_key(|(number, ..)| *number);
        Ok(inside)
    }

    /// A name that a program chose, if something can be called so.
    fn free(&self, folder: &Folder, name: &OsStr) -> Result<String, Errno> {
        let name = name.to_str().ok_or(Errno::EILSEQ)?;
        if name.len() > 255 {
            return Err(Errno::ENAMETOOLONG);
        }
        // Online documents are not shown, but their names are taken.
        let listing = self.world.listed(folder);
        let is_hidden = listing.is_some_and(|listing| {
            let mut items = listing.items.iter();
            items.any(|item| item.name == name && !matches!(item.kind, Kind::File | Kind::Folder))
        });
        if is_hidden {
            return Err(Errno::EEXIST);
        }
        Ok(name.to_owned())
    }

    /// Makes an empty file, or finds the one that is there.
    pub(super) async fn create(&self, parent: u64, name: &OsStr) -> Result<(u64, bool), Errno> {
        let folder = self.folder(parent).await?;
        match self.find(parent, name).await {
            Ok(number) => return Ok((number, false)),
            Err(error) if error == Errno::ENOENT => {}
            Err(error) => return Err(error),
        }
        let name = self.free(&folder, name)?;
        let spot = Spot {
            folder: folder.clone(),
            name: name.clone(),
        };
        let only_in = is_for_a_moment(&name).then_some(self.id);
        let begun = self.world.begin()?;
        // It is uploaded when its writer goes, so it is there from now on.
        let _writer = self.world.show(begun, &spot, only_in, None)?;
        let shown = Shown::only_here(&folder, name.clone());
        let mut nodes = lock(&self.nodes);
        // Another program's question may have shown it already.
        let there = nodes.all.get(&parent);
        let there = there.and_then(|node| node.inside.get(&name).copied());
        let number = there.unwrap_or_else(|| nodes.add(parent, name, What::File(Box::new(shown))));
        Ok((number, true))
    }

    pub(super) async fn make_folder(&self, parent: u64, name: &OsStr) -> Result<u64, Errno> {
        let folder = self.folder(parent).await?;
        if self.find(parent, name).await.is_ok() {
            return Err(Errno::EEXIST);
        }
        let name = self.free(&folder, name)?;
        // A trash of the desktop's own. What is moved there would leave the
        // service and be lost at unmount. Without it, desktops delete instead,
        // and that goes to the service's trash.
        if name.starts_with(".Trash-") || name == ".Trash" {
            return Err(Errno::EPERM);
        }
        let made = async {
            let files = self.world.hub.files(&folder.0).await?;
            files.create_folder(&folder.1, &name).await
        };
        let made = self.world.patiently(made).await.map_err(|problem| {
            self.world.forget(&folder);
            refusal(&problem)
        })?;
        self.world.note(&folder, |items| {
            if !items.iter().any(|item| item.id == made.id) {
                items.push(made);
            }
        });
        self.look(parent, FRESH).await?;
        self.known(parent, &name).ok_or(Errno::EIO)
    }

    /// Finds out whether an upload that is stopped now had arrived. Returns the
    /// file as it is then.
    async fn hold(
        &self,
        parent: u64,
        number: u64,
    ) -> Result<(Shown, Option<super::drafts::Writer>), Errno> {
        let Some(draft) = self.draft(number) else {
            return Ok((self.file(number)?.0, None));
        };
        if draft.has_arrived() {
            // The service has it. Perhaps nothing is left to do here.
            self.look(parent, Duration::ZERO).await?;
            if self.file(number)?.0.item.is_some() && self.world.settle(&draft) {
                return Ok((self.file(number)?.0, None));
            }
        }
        let Some(writer) = self.world.writer(&draft)? else {
            return Ok((self.file(number)?.0, None));
        };
        if draft.was_sent() {
            writer.change(|_| Ok(()))?;
            self.look(parent, Duration::ZERO).await?;
        }
        Ok((self.file(number)?.0, Some(writer)))
    }

    /// Deletes a file here, and puts it in the trash at the service.
    pub(super) async fn delete(&self, parent: u64, name: &OsStr) -> Result<(), Errno> {
        let number = self.find(parent, name).await?;
        let (shown, writer) = self.hold(parent, number).await?;
        if let Some(item) = &shown.item {
            let gone = self.world.trash(&shown.spot.folder, &item.id).await;
            gone.map_err(|problem| refusal(&problem))?;
        }
        if let Some(writer) = &writer {
            self.world.discard(&writer.draft);
        }
        self.end(parent, number);
        Ok(())
    }

    fn end(&self, parent: u64, number: u64) {
        let mut nodes = lock(&self.nodes);
        nodes.remove(parent, number);
        nodes.end(number);
    }

    /// Whether there is nothing in a folder, as the service says now. That
    /// counts what is not shown, too.
    async fn is_empty(&self, number: u64) -> Result<bool, Errno> {
        let folder = self.folder(number).await?;
        let listing = self.world.list(&folder, Duration::ZERO).await;
        let listing = listing.map_err(|problem| refusal(&problem))?;
        let drafts = self.world.drafts.names(&folder).1;
        Ok(listing.items.is_empty() && drafts.is_empty())
    }

    pub(super) async fn delete_folder(&self, parent: u64, name: &OsStr) -> Result<(), Errno> {
        let number = self.find(parent, name).await?;
        let item = match self.what(number) {
            Some((What::Folder(_, Some(item)), _)) => item,
            Some((What::File(_), _)) => return Err(Errno::ENOTDIR),
            _ => return Err(Errno::EPERM),
        };
        if !self.is_empty(number).await? {
            return Err(Errno::ENOTEMPTY);
        }
        let folder = self.folder(parent).await?;
        let gone = self.world.trash(&folder, &item.id).await;
        gone.map_err(|problem| refusal(&problem))?;
        self.end(parent, number);
        Ok(())
    }

    /// Gives something another name or folder, in place of what is there.
    ///
    /// Programs save in several ways. A file that is only here and goes over one
    /// that the service has becomes its new version. When a program first renames
    /// the old file and then writes a new one, the old one is renamed at the
    /// service, and the new one is another file there: nothing tells these two
    /// steps from what a user means by them.
    pub(super) async fn rename(
        &self,
        (from, name): (u64, &OsStr),
        (to, new_name): (u64, &OsStr),
        may_replace: bool,
    ) -> Result<(), Errno> {
        let (from_folder, to_folder) = (self.folder(from).await?, self.folder(to).await?);
        let number = self.find(from, name).await?;
        // Programs copy it themselves then.
        if from_folder.0 != to_folder.0 || !from_folder.1.is_near(&to_folder.1) {
            return Err(Errno::EXDEV);
        }
        let there = match self.find(to, new_name).await {
            Ok(there) => Some(there),
            Err(error) if error == Errno::ENOENT => None,
            Err(error) => return Err(error),
        };
        if there == Some(number) {
            return Ok(());
        }
        if there.is_some() && !may_replace {
            return Err(Errno::EEXIST);
        }
        let new_name = self.free(&to_folder, new_name)?;
        let folders = ((from, &from_folder), (to, &to_folder));
        if let Some((What::Folder(_, Some(item)), _)) = self.what(number) {
            self.rename_folder((number, &item), folders, there, &new_name)
                .await
        } else {
            self.rename_file(number, folders, there, &new_name).await
        }
    }

    async fn rename_folder(
        &self,
        (number, item): (u64, &Item),
        ((from, from_folder), (to, to_folder)): ((u64, &Folder), (u64, &Folder)),
        there: Option<u64>,
        name: &str,
    ) -> Result<(), Errno> {
        let old = match there.map(|there| (there, self.what(there))) {
            None => None,
            Some((there, Some((What::Folder(_, Some(old)), _)))) => {
                if !self.is_empty(there).await? {
                    return Err(Errno::ENOTEMPTY);
                }
                Some(old)
            }
            Some(_) => return Err(Errno::ENOTDIR),
        };
        self.relocate(item, from_folder, to_folder, name, old.as_deref())
            .await?;
        let moved = Item {
            parent: Some(to_folder.1.clone()),
            name: name.to_owned(),
            ..item.clone()
        };
        let what = What::Folder(to_folder.0.clone(), Some(Box::new(moved)));
        self.moved(number, from, to, name, what);
        Ok(())
    }

    async fn rename_file(
        &self,
        number: u64,
        ((from, from_folder), (to, to_folder)): ((u64, &Folder), (u64, &Folder)),
        there: Option<u64>,
        name: &str,
    ) -> Result<(), Errno> {
        let spot = Spot {
            folder: to_folder.clone(),
            name: name.to_owned(),
        };
        let (shown, writer) = self.hold(from, number).await?;
        // What is replaced. An upload of it must not come after this one.
        let (old, old_writer) = match there {
            Some(there) => {
                let (old, writer) = self.hold(to, there).await?;
                if !old.may_change {
                    return Err(Errno::EACCES);
                }
                (old.item, writer)
            }
            None => (None, None),
        };
        let item = match (&writer, shown.item, old) {
            // Only here: it becomes the new version of what is there.
            (Some(writer), None, old) => {
                let stays = writer.draft.is_for_a_moment() && is_for_a_moment(name);
                self.world.replace(writer, &spot, stays, old.as_ref())?;
                old
            }
            // The service has an older content of it. The new one is here, and
            // goes to the file that is replaced.
            (Some(writer), Some(item), Some(old)) => {
                self.world.replace(writer, &spot, false, Some(&old))?;
                if let Err(problem) = self.world.trash(from_folder, &item.id).await {
                    tracing::warn!(%problem, "a file that replaced another one is still there");
                }
                Some(old)
            }
            (writer, Some(item), old) => {
                self.relocate(&item, from_folder, to_folder, name, old.as_ref())
                    .await?;
                if let Some(writer) = writer {
                    self.world.replace(writer, &spot, false, Some(&item))?;
                } else if let Some(old) = &old_writer {
                    self.world.discard(&old.draft);
                }
                Some(Item {
                    parent: Some(to_folder.1.clone()),
                    name: name.to_owned(),
                    ..item
                })
            }
            (None, None, _) => return Err(Errno::ENOENT),
        };
        let what = What::File(Box::new(Shown {
            spot,
            item,
            may_change: true,
        }));
        self.moved(number, from, to, name, what);
        Ok(())
    }

    /// Moves an item at the service. What it replaces goes to the trash, and
    /// comes back if that fails.
    async fn relocate(
        &self,
        item: &Item,
        from: &Folder,
        to: &Folder,
        name: &str,
        old: Option<&Item>,
    ) -> Result<(), Errno> {
        if let Some(old) = old {
            let gone = self.world.trash(to, &old.id).await;
            gone.map_err(|problem| refusal(&problem))?;
        }
        let Err(problem) = self.world.relocate(item, from, to, name).await else {
            return Ok(());
        };
        if let Some(old) = old {
            let back = async {
                let files = self.world.hub.files(&to.0).await?;
                let each = files.restore(std::slice::from_ref(&old.id)).await?;
                each.into_iter().try_for_each(|(_, result)| result)
            };
            if let Err(problem) = self.world.patiently(back).await {
                tracing::error!(%problem, "a file that was to be replaced is in the trash");
            }
        }
        Err(refusal(&problem))
    }

    fn moved(&self, number: u64, from: u64, to: u64, name: &str, what: What) {
        let mut nodes = lock(&self.nodes);
        nodes.remove(from, number);
        nodes.place(to, name.to_owned(), number);
        if let Some(node) = nodes.all.get_mut(&number) {
            node.what = what;
            node.gone = false;
        }
    }

    /// How full the account is that something is in.
    pub(super) async fn storage(&self, number: u64) -> Option<Storage> {
        let accounts = match self.what(number)?.0 {
            What::Accounts => {
                let accounts = self.world.accounts().await.ok()?;
                accounts.iter().map(|account| account.id.clone()).collect()
            }
            What::Folder(account, _) => vec![account],
            What::File(shown) => vec![shown.spot.folder.0],
        };
        self.world.storage(&accounts).await
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        self.world.forget_moments(self.id);
    }
}
