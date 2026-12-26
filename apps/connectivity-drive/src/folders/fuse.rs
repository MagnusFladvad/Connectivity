//! The kernel's questions about one account's folder. Whatever may have to ask
//! the service is answered from a task, so that a slow answer holds up nobody
//! else. Nothing can be written.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fuser::{
    AccessFlags, BackgroundSession, Config, Errno, FileAttr, FileHandle, FileType, Filesystem,
    FopenFlags, Generation, INodeNo, LockOwner, MountOption, OpenAccMode, OpenFlags, ReplyAttr,
    ReplyData, ReplyDirectory, ReplyEmpty, ReplyEntry, ReplyOpen, ReplyXattr, Request, SessionACL,
};
use tokio::runtime::Handle;

use super::readers::saves_copies;
use super::tree::{Listing, TOP, Tree};
use crate::{Item, Kind, OpenFile, Problem};

/// How long the kernel may rely on an answer.
const TTL: Duration = Duration::from_secs(1);
/// Several, so that one question doesn't wait for another.
const THREADS: usize = 4;
/// The kind of file system this says it is. KDE has fixed lists of the kinds
/// that are on a network, and no other way to say so. Being on them puts the
/// folder under "Remote" in Dolphin by itself, and keeps KDE from reading files
/// for previews, which it would save on disk.
const KIND: &str = "sshfs";

/// Shows an account's files at `at`, an empty folder, until it is dropped.
pub(super) fn show(tree: Tree, at: &Path) -> std::io::Result<Session> {
    let ended = Arc::new(AtomicBool::new(false));
    let folder = Folder(Arc::new(Inner {
        tree,
        runtime: Handle::current(),
        user: nix::unistd::getuid().as_raw(),
        group: nix::unistd::getgid().as_raw(),
        next: AtomicU64::new(1),
        files: Mutex::default(),
        folders: Mutex::default(),
        ended: Arc::clone(&ended),
    }));
    let mut config = Config::default();
    config.acl = SessionACL::Owner;
    config.n_threads = Some(THREADS);
    config.mount_options = vec![
        MountOption::FSName("connectivity-drive".to_owned()),
        MountOption::Subtype(KIND.to_owned()),
        MountOption::RO,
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
                None | Some(Kind::Folder) => 0o500,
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
        if flags.acc_mode() != OpenAccMode::O_RDONLY {
            return reply.error(Errno::EROFS);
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
        _: INodeNo,
        open: FileHandle,
        offset: u64,
        size: u32,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyData,
    ) {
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
        _: INodeNo,
        open: FileHandle,
        _: OpenFlags,
        _: Option<LockOwner>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        lock(&self.0.files).remove(&open.0);
        reply.ok();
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
