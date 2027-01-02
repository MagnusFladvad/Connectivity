//! The system's questions about a mount. Each is answered from a task, so that a
//! slow answer holds up nobody else.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use fuser::{
    AccessFlags, BackgroundSession, Config, Errno, FileAttr, FileHandle, FileType, Filesystem,
    FopenFlags, Generation, INodeNo, LockOwner, Mode, MountOption, OpenAccMode, OpenFlags, Owner,
    RenameFlags, ReplyAttr, ReplyCreate, ReplyData, ReplyDirectory, ReplyEmpty, ReplyEntry,
    ReplyOpen, ReplyStatfs, ReplyWrite, Request, SecurityContext, SessionACL, SetAttr, TimeOrNow,
    WriteFlags,
};
use nix::fcntl::OFlag;
use tokio::runtime::Handle;

use super::nodes::{TOP, What};
use super::tree::Tree;
use crate::readers::saves_copies;

/// The system asks each time.
const TTL: Duration = Duration::ZERO;
/// Several, so that one question doesn't wait for another.
const THREADS: usize = 4;
/// How mounts are called in the system's list.
pub(super) const NAME: &str = "connectivity-drive";
/// The kind of file system this says it is. KDE has fixed lists of the kinds
/// that are on a network, and no other way to say so. Being on them puts the
/// folder under "Remote" in Dolphin, and keeps KDE from reading files for
/// previews, which it would save on disk.
const KIND: &str = "sshfs";
/// The size of the parts in which room is counted.
const BLOCK: u32 = 4096;

/// A mount. Dropping it takes it away.
pub(super) struct Session {
    _mount: BackgroundSession,
    ended: Arc<AtomicBool>,
}

impl Session {
    /// Whether someone else took it away, such as the user in the file manager.
    pub(super) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

/// Shows a tree at a place. Must be called where tasks can be started.
pub(super) fn show(tree: Tree, at: &Path) -> std::io::Result<Session> {
    let ended = Arc::new(AtomicBool::new(false));
    let mounted = Mounted {
        tree: Arc::new(tree),
        runtime: Handle::current(),
        ended: Arc::clone(&ended),
    };
    let mut config = Config::default();
    config.acl = SessionACL::Owner;
    config.n_threads = Some(THREADS);
    config.mount_options = vec![
        MountOption::FSName(NAME.to_owned()),
        MountOption::Subtype(KIND.to_owned()),
        MountOption::NoDev,
        MountOption::NoSuid,
        MountOption::NoExec,
        MountOption::DefaultPermissions,
    ];
    Ok(Session {
        _mount: fuser::spawn_mount(mounted, at, &config)?,
        ended,
    })
}

struct Mounted {
    tree: Arc<Tree>,
    runtime: Handle,
    ended: Arc<AtomicBool>,
}

impl Mounted {
    /// Finds an answer in a task, and gives it.
    fn answer<T, F>(
        &self,
        find: impl FnOnce(Arc<Tree>) -> F + Send + 'static,
        give: impl FnOnce(Result<T, Errno>) + Send + 'static,
    ) where
        F: Future<Output = Result<T, Errno>> + Send,
    {
        let tree = Arc::clone(&self.tree);
        self.runtime.spawn(async move { give(find(tree).await) });
    }
}

fn give_empty(reply: ReplyEmpty) -> impl FnOnce(Result<(), Errno>) + Send {
    |result| match result {
        Ok(()) => reply.ok(),
        Err(error) => reply.error(error),
    }
}

fn give_entry(reply: ReplyEntry) -> impl FnOnce(Result<FileAttr, Errno>) + Send {
    |result| match result {
        Ok(attributes) => reply.entry(&TTL, &attributes, Generation(0)),
        Err(error) => reply.error(error),
    }
}

fn give_attributes(reply: ReplyAttr) -> impl FnOnce(Result<FileAttr, Errno>) + Send {
    |result| match result {
        Ok(attributes) => reply.attr(&TTL, &attributes),
        Err(error) => reply.error(error),
    }
}

fn appends(flags: OpenFlags) -> bool {
    OFlag::from_bits_truncate(flags.0).contains(OFlag::O_APPEND)
}

impl Filesystem for Mounted {
    fn destroy(&self) {
        self.ended.store(true, Ordering::Relaxed);
    }

    fn lookup(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let name = name.to_owned();
        self.answer(
            async move |tree: Arc<Tree>| {
                let number = tree.find(folder.0, &name).await?;
                tree.attributes(number)
            },
            give_entry(reply),
        );
    }

    fn forget(&self, _: &Request, number: INodeNo, _: u64) {
        self.tree.forget(number.0);
    }

    fn getattr(&self, _: &Request, number: INodeNo, open: Option<FileHandle>, reply: ReplyAttr) {
        self.answer(
            async move |tree: Arc<Tree>| {
                if number.0 == TOP {
                    tree.look_at_top().await;
                }
                tree.attributes_open(number.0, open.map(|open| open.0))
            },
            give_attributes(reply),
        );
    }

    fn setattr(
        &self,
        _: &Request,
        number: INodeNo,
        changes: SetAttr,
        open: Option<FileHandle>,
        _: bool,
        reply: ReplyAttr,
    ) {
        self.answer(
            async move |tree: Arc<Tree>| {
                let (number, open) = (number.0, open.map(|open| open.0));
                let now = tree.attributes_open(number, open)?;
                // Everything belongs to the user. Who may do what with a file is
                // the service's matter, so a mode is accepted and forgotten.
                if changes.uid.is_some_and(|user| user != now.uid)
                    || changes.gid.is_some_and(|group| group != now.gid)
                {
                    return Err(Errno::EPERM);
                }
                if let Some(size) = changes.size {
                    tree.resize(number, open, size).await?;
                }
                if let Some(when) = changes.mtime
                    && now.kind == FileType::RegularFile
                {
                    let when = match when {
                        TimeOrNow::SpecificTime(when) => when,
                        TimeOrNow::Now => SystemTime::now(),
                    };
                    tree.date(number, open, when).await?;
                }
                tree.attributes_open(number, open)
            },
            give_attributes(reply),
        );
    }

    fn readdir(
        &self,
        _: &Request,
        folder: INodeNo,
        _: FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        let tree = Arc::clone(&self.tree);
        self.runtime.spawn(async move {
            let inside = match tree.inside(folder.0, offset == 0).await {
                Ok(inside) => inside,
                Err(error) => return reply.error(error),
            };
            // By number, so that one that is deleted meanwhile moves no other.
            let dots = [(1, "."), (2, "..")];
            let dots = dots.map(|(at, name)| (at, folder.0, name, FileType::Directory));
            let inside = inside
                .iter()
                .map(|(number, name, kind)| (number + 2, *number, name.as_str(), *kind));
            for (at, number, name, kind) in dots.into_iter().chain(inside) {
                if at > offset && reply.add(INodeNo(number), at, kind, name) {
                    break;
                }
            }
            reply.ok();
        });
    }

    fn open(&self, asks: &Request, number: INodeNo, flags: OpenFlags, _: bool, reply: ReplyOpen) {
        let (writes, pid) = (flags.acc_mode() != OpenAccMode::O_RDONLY, asks.pid());
        self.answer(
            async move |tree: Arc<Tree>| {
                // They would keep a copy of it, or of a picture of it.
                if saves_copies(pid) {
                    return Err(Errno::EACCES);
                }
                tree.open(number.0, writes, appends(flags)).await
            },
            |result: Result<(u64, FopenFlags), Errno>| match result {
                Ok((handle, flags)) => reply.opened(FileHandle(handle), flags),
                Err(error) => reply.error(error),
            },
        );
    }

    fn create(
        &self,
        _: &Request,
        folder: INodeNo,
        name: &OsStr,
        _: Mode,
        _: Mode,
        flags: OpenFlags,
        _: bool,
        _: Owner,
        _: &[SecurityContext<'_>],
        reply: ReplyCreate,
    ) {
        let name = name.to_owned();
        let is_new = OFlag::from_bits_truncate(flags.0).contains(OFlag::O_EXCL);
        self.answer(
            async move |tree: Arc<Tree>| {
                let ways = (is_new, appends(flags));
                let (number, handle, flags) = tree.create_open(folder.0, &name, ways).await?;
                Ok((tree.attributes(number)?, handle, flags))
            },
            |result: Result<(FileAttr, u64, FopenFlags), Errno>| match result {
                Ok((attributes, handle, flags)) => {
                    let handle = FileHandle(handle);
                    reply.created(&TTL, &attributes, Generation(0), handle, flags);
                }
                Err(error) => reply.error(error),
            },
        );
    }

    fn read(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        offset: u64,
        size: u32,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyData,
    ) {
        self.answer(
            async move |tree: Arc<Tree>| {
                let handle = tree.handle(open.0)?;
                tree.read(&handle, offset, size).await
            },
            |result: Result<Vec<u8>, Errno>| match result {
                Ok(bytes) => reply.data(&bytes),
                Err(error) => reply.error(error),
            },
        );
    }

    fn write(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        offset: u64,
        bytes: &[u8],
        _: WriteFlags,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyWrite,
    ) {
        let bytes = bytes.to_vec();
        self.answer(
            async move |tree: Arc<Tree>| {
                let handle = tree.handle(open.0)?;
                tree.write(&handle, offset, bytes).await
            },
            |result: Result<u32, Errno>| match result {
                Ok(written) => reply.written(written),
                Err(error) => reply.error(error),
            },
        );
    }

    /// Nothing waits: each write is answered when it is done.
    fn flush(&self, _: &Request, _: INodeNo, _: FileHandle, _: LockOwner, reply: ReplyEmpty) {
        reply.ok();
    }

    fn fsync(&self, _: &Request, _: INodeNo, open: FileHandle, _: bool, reply: ReplyEmpty) {
        self.answer(
            async move |tree: Arc<Tree>| tree.sync(open.0).await,
            give_empty(reply),
        );
    }

    fn fsyncdir(&self, _: &Request, _: INodeNo, _: FileHandle, _: bool, reply: ReplyEmpty) {
        reply.ok();
    }

    fn release(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        _: OpenFlags,
        _: Option<LockOwner>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        self.answer(
            async move |tree: Arc<Tree>| {
                let handle = super::lock(&tree.handles).remove(&open.0);
                drop(handle);
                Ok(())
            },
            give_empty(reply),
        );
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
        let name = name.to_owned();
        self.answer(
            async move |tree: Arc<Tree>| {
                let number = tree.make_folder(folder.0, &name).await?;
                tree.attributes(number)
            },
            give_entry(reply),
        );
    }

    fn unlink(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let name = name.to_owned();
        self.answer(
            async move |tree: Arc<Tree>| tree.delete(folder.0, &name).await,
            give_empty(reply),
        );
    }

    fn rmdir(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let name = name.to_owned();
        self.answer(
            async move |tree: Arc<Tree>| tree.delete_folder(folder.0, &name).await,
            give_empty(reply),
        );
    }

    fn rename(
        &self,
        _: &Request,
        folder: INodeNo,
        name: &OsStr,
        new_folder: INodeNo,
        new_name: &OsStr,
        flags: RenameFlags,
        _: Option<Owner>,
        reply: ReplyEmpty,
    ) {
        if !(flags - RenameFlags::RENAME_NOREPLACE).is_empty() {
            return reply.error(Errno::EINVAL);
        }
        let may_replace = !flags.contains(RenameFlags::RENAME_NOREPLACE);
        let (name, new_name) = (name.to_owned(), new_name.to_owned());
        self.answer(
            async move |tree: Arc<Tree>| {
                let (from, to) = ((folder.0, &*name), (new_folder.0, &*new_name));
                tree.rename(from, to, may_replace).await
            },
            give_empty(reply),
        );
    }

    fn statfs(&self, _: &Request, number: INodeNo, reply: ReplyStatfs) {
        let tree = Arc::clone(&self.tree);
        self.runtime.spawn(async move {
            // If nobody knows, there is room: else programs wouldn't even try.
            let unknown = (1 << 40, 1 << 40);
            let (total, free) = match tree.storage(number.0).await {
                Some(storage) if storage.total > 0 => {
                    (storage.total, storage.total.saturating_sub(storage.used))
                }
                _ => unknown,
            };
            let block = u64::from(BLOCK);
            let free = free / block;
            reply.statfs(total / block, free, free, 0, 0, BLOCK, 255, BLOCK);
        });
    }

    fn access(&self, _: &Request, number: INodeNo, _: AccessFlags, reply: ReplyEmpty) {
        // The system decides it by the attributes.
        match self.tree.what(number.0) {
            Some((What::Accounts | What::Folder(..) | What::File(_), _)) => reply.ok(),
            None => reply.error(Errno::ENOENT),
        }
    }
}
