//! The kernel's questions about one account's folder. Whatever may have to ask
//! the service is answered from a task, so that a slow answer holds up nobody
//! else. Files and folders can be added. What is there already can't be changed.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fuser::{
    AccessFlags, BackgroundSession, Config, Errno, FileAttr, FileHandle, FileType, Filesystem,
    FopenFlags, Generation, INodeNo, LockOwner, Mode, MountOption, OpenAccMode, OpenFlags, Owner,
    RenameFlags, ReplyAttr, ReplyCreate, ReplyData, ReplyDirectory, ReplyEmpty, ReplyEntry,
    ReplyOpen, ReplyStatfs, ReplyWrite, ReplyXattr, Request, SecurityContext, SessionACL, SetAttr,
    TimeOrNow, WriteFlags,
};
use tokio::runtime::Handle;

use super::incoming::{Incoming, is_killed, may_add, whole_name};
use super::readers::saves_copies;
use super::tree::{Listing, TOP, Tree};
use crate::{Item, Kind, OpenFile, Problem};

/// How long the kernel may rely on an answer.
const TTL: Duration = Duration::from_secs(1);
/// Several, so that one question doesn't wait for another.
const THREADS: usize = 4;
/// Files that are added have numbers from here on, far above the others.
const ADDED: u64 = 1 << 62;
/// How long a file that is called a part may wait for its real name.
const PART: Duration = Duration::from_secs(10);
/// The kind of file system this says it is. KDE has fixed lists of the kinds
/// that are on a network, and no other way to say so. Being on them puts the
/// folder under "Remote" in Dolphin by itself, and keeps KDE from reading files
/// for previews, which it would save on disk.
pub(crate) const KIND: &str = "sshfs";

/// Shows an account's files at `at`, an empty folder, until it is dropped. What
/// is added waits on the disk of the folder `waiting`, without a name.
pub(super) fn show(tree: Tree, at: &Path, waiting: PathBuf) -> std::io::Result<Session> {
    let ended = Arc::new(AtomicBool::new(false));
    let folder = Folder(Arc::new(Inner {
        tree,
        runtime: Handle::current(),
        user: nix::unistd::getuid().as_raw(),
        group: nix::unistd::getgid().as_raw(),
        next: AtomicU64::new(1),
        files: Mutex::default(),
        folders: Mutex::default(),
        added: Mutex::default(),
        waiting,
        ended: Arc::clone(&ended),
    }));
    let mut config = Config::default();
    config.acl = SessionACL::Owner;
    config.n_threads = Some(THREADS);
    config.mount_options = vec![
        MountOption::FSName("connectivity-drive".to_owned()),
        MountOption::Subtype(KIND.to_owned()),
        MountOption::NoDev,
        MountOption::NoSuid,
        MountOption::NoExec,
        MountOption::DefaultPermissions,
    ];
    Ok(Session {
        _mount: fuser::spawn_mount(folder, at, &config)?,
        ended,
    })
}

/// A folder that is shown. Dropping it takes the folder away.
pub(super) struct Session {
    _mount: BackgroundSession,
    ended: Arc<AtomicBool>,
}

impl Session {
    /// Whether someone else took the folder away, such as the user in the file
    /// manager.
    pub(super) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

#[derive(Clone)]
struct Folder(Arc<Inner>);

struct Inner {
    tree: Tree,
    runtime: Handle,
    user: u32,
    group: u32,
    /// The number of the next open file or folder.
    next: AtomicU64,
    files: Mutex<HashMap<u64, Arc<dyn OpenFile>>>,
    folders: Mutex<HashMap<u64, Arc<Listing>>>,
    /// What programs added, by its number.
    added: Mutex<HashMap<u64, Arc<Incoming>>>,
    waiting: PathBuf,
    ended: Arc<AtomicBool>,
}

impl Inner {
    fn attributes(&self, number: u64, item: Option<&Item>) -> FileAttr {
        let is_folder = item.is_none_or(Item::is_folder);
        let size = item.and_then(|item| item.size).unwrap_or(0);
        let changed = item.map_or(0, |item| u64::try_from(item.changed).unwrap_or(0));
        let changed = UNIX_EPOCH + Duration::from_secs(changed);
        FileAttr {
            ino: INodeNo(number),
            size,
            blocks: size.div_ceil(512),
            atime: changed,
            mtime: changed,
            ctime: changed,
            crtime: changed,
            kind: if is_folder {
                FileType::Directory
            } else {
                FileType::RegularFile
            },
            perm: match item.map(|item| item.kind) {
                None | Some(Kind::Folder) => 0o700,
                Some(Kind::File) => 0o400,
                // It has no content that a program could read.
                Some(Kind::Document | Kind::Spreadsheet) => 0,
            },
            nlink: 1,
            uid: self.user,
            gid: self.group,
            rdev: 0,
            blksize: 4096,
            flags: 0,
        }
    }

    /// The attributes of a file that was added.
    fn added_attributes(&self, number: u64, added: &Incoming) -> FileAttr {
        let size = added.copy.metadata().map_or(0, |about| about.len());
        let changed = added.changed();
        FileAttr {
            size,
            blocks: size.div_ceil(512),
            atime: changed,
            mtime: changed,
            ctime: changed,
            crtime: changed,
            kind: FileType::RegularFile,
            perm: 0o600,
            ..self.attributes(number, None)
        }
    }

    fn added(&self, number: u64) -> Option<Arc<Incoming>> {
        lock(&self.added).get(&number).cloned()
    }

    /// The number of what was added to a folder with this name.
    fn added_as(&self, folder: u64, name: &str) -> Option<(u64, Arc<Incoming>)> {
        let added = lock(&self.added);
        let found = added
            .iter()
            .find(|(_, one)| one.folder == folder && one.name == name);
        found.map(|(number, one)| (*number, Arc::clone(one)))
    }

    /// Uploads what was added, if it isn't yet.
    async fn send(&self, added: &Incoming) -> Result<(), Problem> {
        let (files, folder) = self.tree.folder(added.folder).await?;
        added.send(&*files, &folder).await?;
        self.tree.outdate(added.folder).await;
        Ok(())
    }

    fn keep<T>(&self, open: &Mutex<HashMap<u64, T>>, one: T) -> FileHandle {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        lock(open).insert(number, one);
        FileHandle(number)
    }
}

fn lock<T>(open: &Mutex<HashMap<u64, T>>) -> std::sync::MutexGuard<'_, HashMap<u64, T>> {
    open.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a program is told. The reason goes in the log, without names.
fn refusal(problem: &Problem) -> Errno {
    match problem {
        Problem::Gone => Errno::ENOENT,
        Problem::NotAFolder => Errno::ENOTDIR,
        Problem::NotAFile => Errno::EISDIR,
        Problem::OnlyInBrowser => Errno::EACCES,
        Problem::NameTaken { .. } => Errno::EEXIST,
        Problem::BadName => Errno::EINVAL,
        Problem::Full => Errno::ENOSPC,
        _ => {
            tracing::warn!(%problem, "can't answer the file manager");
            Errno::EIO
        }
    }
}

impl Filesystem for Folder {
    fn destroy(&self) {
        self.0.ended.store(true, Ordering::Relaxed);
    }

    fn lookup(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let Some(name) = name.to_str().map(ToOwned::to_owned) else {
            return reply.error(Errno::ENOENT);
        };
        if let Some((number, added)) = self.0.added_as(folder.0, &name)
            && !added.is_sent()
        {
            let attributes = self.0.added_attributes(number, &added);
            return reply.entry(&TTL, &attributes, Generation(0));
        }
        let this = Arc::clone(&self.0);
        self.0.runtime.spawn(async move {
            let found = match this.tree.find(folder.0, &name).await {
                Ok(found) => found.and_then(|number| Some((number, this.tree.item(number)?.1))),
                Err(problem) => return reply.error(refusal(&problem)),
            };
            match found {
                Some((number, item)) => {
                    let attributes = this.attributes(number, Some(&item));
                    reply.entry(&TTL, &attributes, Generation(0));
                }
                None => reply.error(Errno::ENOENT),
            }
        });
    }

    fn getattr(&self, _: &Request, number: INodeNo, _: Option<FileHandle>, reply: ReplyAttr) {
        if let Some(added) = self.0.added(number.0) {
            return reply.attr(&TTL, &self.0.added_attributes(number.0, &added));
        }
        let item = self.0.tree.item(number.0).map(|(_, item)| item);
        if item.is_none() && number.0 != TOP {
            return reply.error(Errno::ENOENT);
        }
        let mut attributes = self.0.attributes(number.0, item.as_ref());
        if item.is_none() {
            attributes.mtime = SystemTime::now();
        }
        reply.attr(&TTL, &attributes);
    }

    fn opendir(&self, _: &Request, folder: INodeNo, _: OpenFlags, reply: ReplyOpen) {
        let this = Arc::clone(&self.0);
        self.0.runtime.spawn(async move {
            match this.tree.list(folder.0).await {
                Ok(listing) => {
                    let open = this.keep(&this.folders, listing);
                    reply.opened(open, FopenFlags::empty());
                }
                Err(problem) => reply.error(refusal(&problem)),
            }
        });
    }

    fn readdir(
        &self,
        _: &Request,
        folder: INodeNo,
        open: FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        let Some(listing) = lock(&self.0.folders).get(&open.0).cloned() else {
            return reply.error(Errno::EBADF);
        };
        let above = self.0.tree.item(folder.0).map_or(TOP, |(above, _)| above);
        let dots = [(".", folder.0), ("..", above)];
        let entries = listing.entries.iter().map(|(name, n)| (name.as_str(), *n));
        let from = usize::try_from(offset).unwrap_or(usize::MAX);
        for (next, (name, number)) in (offset + 1..).zip(dots.into_iter().chain(entries).skip(from))
        {
            let item = self.0.tree.item(number);
            let kind = if item.is_none_or(|(_, item)| item.is_folder()) {
                FileType::Directory
            } else {
                FileType::RegularFile
            };
            if reply.add(INodeNo(number), next, kind, name) {
                break;
            }
        }
        reply.ok();
    }

    fn releasedir(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        _: OpenFlags,
        reply: ReplyEmpty,
    ) {
        lock(&self.0.folders).remove(&open.0);
        reply.ok();
    }

    fn open(&self, asks: &Request, number: INodeNo, flags: OpenFlags, _: bool, reply: ReplyOpen) {
        if self.0.added(number.0).is_some() {
            return reply.opened(FileHandle(0), FopenFlags::empty());
        }
        if flags.acc_mode() != OpenAccMode::O_RDONLY {
            return reply.error(Errno::EACCES);
        }
        if saves_copies(asks.pid()) {
            return reply.error(Errno::EACCES);
        }
        let this = Arc::clone(&self.0);
        self.0.runtime.spawn(async move {
            match this.tree.open(number.0).await {
                Ok(file) => {
                    let size = this.tree.item(number.0).and_then(|(_, item)| item.size);
                    // Without a size, programs read until nothing comes.
                    let flags = if size.is_none() {
                        FopenFlags::FOPEN_DIRECT_IO
                    } else {
                        FopenFlags::empty()
                    };
                    reply.opened(this.keep(&this.files, file), flags);
                }
                Err(problem) => reply.error(refusal(&problem)),
            }
        });
    }

    fn read(
        &self,
        _: &Request,
        number: INodeNo,
        open: FileHandle,
        offset: u64,
        size: u32,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyData,
    ) {
        if let Some(added) = self.0.added(number.0) {
            let mut bytes = vec![0; size as usize];
            return match added.copy.read_at(&mut bytes, offset) {
                Ok(read) => reply.data(&bytes[..read]),
                Err(error) => reply.error(error.into()),
            };
        }
        let Some(file) = lock(&self.0.files).get(&open.0).cloned() else {
            return reply.error(Errno::EBADF);
        };
        self.0.runtime.spawn(async move {
            match file.read_at(offset, size as usize).await {
                Ok(bytes) => reply.data(&bytes),
                Err(problem) => reply.error(refusal(&problem)),
            }
        });
    }

    fn release(
        &self,
        _: &Request,
        number: INodeNo,
        open: FileHandle,
        _: OpenFlags,
        _: Option<LockOwner>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        if let Some(added) = self.0.added(number.0) {
            let this = Arc::clone(&self.0);
            self.0.runtime.spawn(async move {
                if added.is_part() {
                    // Its real name comes at once, if it has one.
                    tokio::time::sleep(PART).await;
                }
                if (added.is_empty() || added.is_part())
                    && let Err(problem) = this.send(&added).await
                {
                    tracing::warn!(%problem, "can't add a file");
                }
            });
            return reply.ok();
        }
        lock(&self.0.files).remove(&open.0);
        reply.ok();
    }

    fn create(
        &self,
        _: &Request,
        folder: INodeNo,
        name: &OsStr,
        _: Mode,
        _: Mode,
        _: OpenFlags,
        _: bool,
        _: Owner,
        _: &[SecurityContext<'_>],
        reply: ReplyCreate,
    ) {
        let Some(name) = name.to_str().filter(|name| may_add(name)) else {
            return reply.error(Errno::EACCES);
        };
        let (this, name) = (Arc::clone(&self.0), name.to_owned());
        self.0.runtime.spawn(async move {
            // When a file manager replaces a file, it writes a part first. KDE's
            // doesn't tell the user if the last step fails, so the first does.
            if let Some(whole) = whole_name(&name) {
                match this.tree.find(folder.0, whole).await {
                    Ok(None) => {}
                    Ok(Some(_)) => return reply.error(Errno::EACCES),
                    Err(problem) => return reply.error(refusal(&problem)),
                }
            }
            let copy = std::fs::create_dir_all(&this.waiting)
                .and_then(|()| tempfile::tempfile_in(&this.waiting));
            let copy = match copy {
                Ok(copy) => copy,
                Err(error) => return reply.error(error.into()),
            };
            let added = Incoming::new(folder.0, name, copy);
            let number = ADDED + this.next.fetch_add(1, Ordering::Relaxed);
            let attributes = this.added_attributes(number, &added);
            lock(&this.added).insert(number, added);
            let flags = FopenFlags::empty();
            reply.created(&TTL, &attributes, Generation(0), FileHandle(0), flags);
        });
    }

    fn write(
        &self,
        _: &Request,
        number: INodeNo,
        _: FileHandle,
        offset: u64,
        data: &[u8],
        _: WriteFlags,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyWrite,
    ) {
        let Some(added) = self.0.added(number.0) else {
            return reply.error(Errno::EBADF);
        };
        match added.copy.write_all_at(data, offset) {
            Ok(()) => {
                added.touch();
                // The kernel never sends more than a few megabytes.
                reply.written(u32::try_from(data.len()).unwrap_or(u32::MAX));
            }
            Err(error) => reply.error(error.into()),
        }
    }

    fn setattr(
        &self,
        _: &Request,
        number: INodeNo,
        changes: SetAttr,
        _: Option<FileHandle>,
        _: bool,
        reply: ReplyAttr,
    ) {
        let Some(added) = self.0.added(number.0) else {
            let item = self.0.tree.item(number.0);
            // Programs set these after they have closed a copy.
            let was_added = item
                .as_ref()
                .is_some_and(|(folder, item)| self.0.added_as(*folder, &item.name).is_some());
            return if was_added && changes.size.is_none() {
                let item = item.map(|(_, item)| item);
                reply.attr(&TTL, &self.0.attributes(number.0, item.as_ref()));
            } else {
                reply.error(Errno::EACCES);
            };
        };
        if let Some(size) = changes.size {
            if let Err(error) = added.copy.set_len(size) {
                return reply.error(error.into());
            }
            added.touch();
        }
        match changes.mtime {
            Some(TimeOrNow::SpecificTime(when)) => added.set_changed(when),
            Some(TimeOrNow::Now) => added.set_changed(SystemTime::now()),
            None => {}
        }
        // Permissions and owners mean nothing at a service. Programs that copy
        // set them, and would take a refusal for a failure.
        reply.attr(&TTL, &self.0.added_attributes(number.0, &added));
    }

    /// A program closes a file. It gets the answer once an added one is at the
    /// service.
    fn flush(
        &self,
        asks: &Request,
        number: INodeNo,
        _: FileHandle,
        _: LockOwner,
        reply: ReplyEmpty,
    ) {
        let Some(added) = self.0.added(number.0) else {
            return reply.ok();
        };
        if is_killed(asks.pid()) {
            added.abandon();
            return reply.ok();
        }
        // Shells close a file once before anything is written to it. One that
        // stays empty is uploaded when nobody has it open any more.
        if added.is_empty() || added.is_part() {
            return reply.ok();
        }
        let this = Arc::clone(&self.0);
        self.0.runtime.spawn(async move {
            match this.send(&added).await {
                Ok(()) => reply.ok(),
                Err(problem) => reply.error(refusal(&problem)),
            }
        });
    }

    fn fsync(&self, _: &Request, _: INodeNo, _: FileHandle, _: bool, reply: ReplyEmpty) {
        // The upload comes when the file is closed.
        reply.ok();
    }

    fn forget(&self, _: &Request, number: INodeNo, _: u64) {
        lock(&self.0.added).remove(&number.0);
    }

    fn mkdir(
        &self,
        _: &Request,
        folder: INodeNo,
        name: &OsStr,
        _: Mode,
        _: Mode,
        _: Owner,
        _: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        let Some(name) = name.to_str().filter(|name| may_add(name)) else {
            return reply.error(Errno::EACCES);
        };
        let (this, name) = (Arc::clone(&self.0), name.to_owned());
        self.0.runtime.spawn(async move {
            let made = async {
                let (files, id) = this.tree.folder(folder.0).await?;
                files.create_folder(&id, &name).await?;
                this.tree.outdate(folder.0).await;
                let number = this.tree.find(folder.0, &name).await?;
                number.ok_or(Problem::Gone)
            };
            match made.await {
                Ok(number) => {
                    let item = this.tree.item(number).map(|(_, item)| item);
                    let attributes = this.attributes(number, item.as_ref());
                    reply.entry(&TTL, &attributes, Generation(0));
                }
                Err(problem) => reply.error(refusal(&problem)),
            }
        });
    }

    /// Only for a file that was just added: a copy that the user cancels is
    /// taken away by the program that made it.
    fn unlink(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let added = name
            .to_str()
            .and_then(|name| self.0.added_as(folder.0, name));
        let Some((number, added)) = added else {
            return reply.error(Errno::EACCES);
        };
        let this = Arc::clone(&self.0);
        self.0.runtime.spawn(async move {
            added.abandon();
            let trashed = async {
                if let Some(id) = added.sent().await {
                    let (files, _) = this.tree.folder(folder.0).await?;
                    for (_, result) in files.trash(&[id]).await? {
                        result?;
                    }
                    this.tree.outdate(folder.0).await;
                }
                Ok(())
            };
            match trashed.await {
                Ok(()) => {
                    lock(&this.added).remove(&number);
                    reply.ok();
                }
                Err(problem) => reply.error(refusal(&problem)),
            }
        });
    }

    /// Only for a file that was just added as a part, which now gets its real
    /// name. It replaces nothing.
    fn rename(
        &self,
        _: &Request,
        folder: INodeNo,
        name: &OsStr,
        to: INodeNo,
        new: &OsStr,
        _: RenameFlags,
        _: Option<Owner>,
        reply: ReplyEmpty,
    ) {
        let added = name
            .to_str()
            .filter(|name| whole_name(name).is_some())
            .and_then(|name| self.0.added_as(folder.0, name));
        let (Some((number, added)), Some(new)) = (added, new.to_str()) else {
            return reply.error(Errno::EACCES);
        };
        if to != folder || !may_add(new) || added.is_sent() {
            return reply.error(Errno::EACCES);
        }
        let (this, new) = (Arc::clone(&self.0), new.to_owned());
        self.0.runtime.spawn(async move {
            let sent = async {
                let (files, id) = this.tree.folder(folder.0).await?;
                if this.tree.find(folder.0, &new).await?.is_some() {
                    return Err(Problem::NameTaken { existing: None });
                }
                added.send_as(&*files, &id, &new).await?;
                this.tree.outdate(folder.0).await;
                Ok(())
            };
            match sent.await {
                Ok(()) => {
                    lock(&this.added).remove(&number);
                    reply.ok();
                }
                Err(problem) => reply.error(refusal(&problem)),
            }
        });
    }

    /// How much room there is. Programs look before they copy.
    fn statfs(&self, _: &Request, _: INodeNo, reply: ReplyStatfs) {
        const BLOCK: u32 = 4096;
        let this = Arc::clone(&self.0);
        self.0.runtime.spawn(async move {
            let storage = async { this.tree.folder(TOP).await?.0.storage().await };
            let (all, free) = match storage.await {
                Ok(storage) => (storage.total, storage.total.saturating_sub(storage.used)),
                Err(problem) => return reply.error(refusal(&problem)),
            };
            let (all, free) = (all / u64::from(BLOCK), free / u64::from(BLOCK));
            reply.statfs(all, free, free, 0, 0, BLOCK, 240, BLOCK);
        });
    }

    fn getxattr(&self, _: &Request, _: INodeNo, _: &OsStr, _: u32, reply: ReplyXattr) {
        reply.error(Errno::ENOTSUP);
    }

    fn listxattr(&self, _: &Request, _: INodeNo, _: u32, reply: ReplyXattr) {
        reply.error(Errno::ENOTSUP);
    }

    fn access(&self, _: &Request, _: INodeNo, _: AccessFlags, reply: ReplyEmpty) {
        // The kernel checks the permissions itself.
        reply.ok();
    }
}
