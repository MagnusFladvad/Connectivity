//! Items that are handed to other programs: dragged out of the window, or cut
//! or copied there and pasted elsewhere.
//!
//! Programs hand each other the places of files, so the items get places. They
//! are in a folder in memory that shows nothing: only who was given a place can
//! find it. A file is downloaded when a program reads it there. When a program
//! moves an item, it reads it and then deletes it; only then does the item go to
//! the trash at the service.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, UNIX_EPOCH};

use accounts_client::AccountId;
use fuser::{
    Config, Errno, FileAttr, FileHandle, FileType, Filesystem, FopenFlags, Generation, INodeNo,
    LockOwner, MountOption, OpenAccMode, OpenFlags, ReplyAttr, ReplyData, ReplyDirectory,
    ReplyEmpty, ReplyEntry, ReplyOpen, Request, SessionACL,
};
use tokio::io::AsyncWrite;
use tokio::runtime::Handle;
use tokio::sync::{broadcast, watch};
use tokio::task::AbortHandle;

use crate::files::{local_name, numbered};
use crate::transfers::{Arrived, take_away};
use crate::{Hub, Item, Kind, Problem};

/// An item that another program has moved away.
#[derive(Clone, Debug)]
pub struct Moved {
    /// Its name.
    pub name: String,
    /// Whether the original could be put in the trash.
    pub result: Result<(), Problem>,
}

/// The places of items for other programs.
#[derive(Clone)]
pub struct Handed(Arc<Inner>);

struct Inner {
    hub: Arc<Hub>,
    under: PathBuf,
    shown: Mutex<Option<Shown>>,
    nodes: Mutex<Vec<Node>>,
    /// The files that are being read.
    open: Mutex<HashMap<u64, Arc<Fetch>>>,
    moved: broadcast::Sender<Moved>,
}

/// The folder in memory.
struct Shown {
    at: PathBuf,
    _session: fuser::BackgroundSession,
    /// The helper removes the folder when this closes: also when the app
    /// crashes.
    _until: Option<ChildStdin>,
}

/// Something in the folder. Its number is its place in the list, after the
/// folder's own.
#[derive(Clone)]
struct Node {
    parent: u64,
    name: String,
    what: What,
    /// What is in it, once somebody looked.
    inside: Option<Vec<u64>>,
    gone: bool,
}

#[derive(Clone)]
enum What {
    /// Items that were handed out together.
    Together {
        may_go: bool,
        arrived: Arc<Mutex<Arrived>>,
    },
    Item(AccountId, Box<Item>),
}

const TOP: u64 = 1;
/// The kernel asks each time.
const TTL: Duration = Duration::ZERO;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Handed {
    /// Nothing yet. `under` is a folder in memory.
    #[must_use]
    pub fn new(hub: Arc<Hub>, under: &Path) -> Self {
        Self(Arc::new(Inner {
            hub,
            under: under.to_owned(),
            shown: Mutex::default(),
            nodes: Mutex::default(),
            open: Mutex::default(),
            moved: broadcast::channel(64).0,
        }))
    }

    /// Tells about items that other programs moved away.
    #[must_use]
    pub fn watch(&self) -> broadcast::Receiver<Moved> {
        self.0.moved.subscribe()
    }

    /// Gives items places, which they keep until the app is closed. Documents
    /// that are no files get none. `may_go`: the items may be moved away. Else
    /// they stay at the service when a program deletes them from their places.
    pub fn hand_out(
        &self,
        items: &[(AccountId, Item)],
        may_go: bool,
    ) -> Result<Vec<PathBuf>, Problem> {
        let at = self.0.show()?;
        // Nobody can guess it.
        let name = format!("{:032x}", rand::random::<u128>());
        let at = at.join(&name);
        let what = What::Together {
            may_go,
            arrived: Arc::default(),
        };
        let together = self.0.add(TOP, name, what);
        let items = items.to_vec();
        let numbers = self.0.fill(together, items);
        let nodes = lock(&self.0.nodes);
        Ok(numbers
            .into_iter()
            .filter_map(|number| Some(at.join(&get(&nodes, number)?.name)))
            .collect())
    }
}

impl Handed {
    /// Takes back that items may be moved away.
    pub fn keep(&self, places: &[PathBuf]) {
        let mut nodes = lock(&self.0.nodes);
        for node in &mut *nodes {
            if let What::Together { may_go, .. } = &mut node.what
                && places.iter().any(|place| {
                    place.parent().and_then(Path::file_name) == Some(OsStr::new(&node.name))
                })
            {
                *may_go = false;
            }
        }
    }
}

fn get(nodes: &[Node], number: u64) -> Option<&Node> {
    nodes.get(usize::try_from(number.checked_sub(2)?).ok()?)
}

impl Inner {
    /// The folder in memory. It is made when it is first needed.
    fn show(self: &Arc<Self>) -> Result<PathBuf, Problem> {
        let mut shown = lock(&self.shown);
        if let Some(shown) = &*shown {
            return Ok(shown.at.clone());
        }
        let no_fuse = |error: std::io::Error| {
            Problem::other(format!(
                "Files can't be given to other programs. Drive needs the system's FUSE (the \
                 package fuse3) for it. ({error})"
            ))
        };
        std::fs::create_dir_all(&self.under)?;
        crate::opened::clean(&self.under);
        // Its name has the number of this process, so that it is known later
        // whether anything still shows it.
        let at = tempfile::Builder::new()
            .prefix(&format!("{}-", std::process::id()))
            .tempdir_in(&self.under)?
            .keep();
        let mut config = Config::default();
        config.acl = SessionACL::Owner;
        config.n_threads = Some(1);
        config.mount_options = vec![
            MountOption::FSName("connectivity-drive".to_owned()),
            MountOption::NoDev,
            MountOption::NoSuid,
            MountOption::NoExec,
            MountOption::DefaultPermissions,
        ];
        let owner = at.metadata()?;
        let files = Files {
            inner: Arc::clone(self),
            runtime: Handle::current(),
            owner: (owner.uid(), owner.gid()),
        };
        let session = fuser::spawn_mount(files, &at, &config).map_err(no_fuse)?;
        let helper = Command::new("sh")
            .args([
                "-c",
                "read -r _; fusermount3 -u -z -q -- \"$1\"; rmdir -- \"$1\"",
                "sh",
            ])
            .arg(&at)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        let until = helper.ok().and_then(|mut helper| helper.stdin.take());
        *shown = Some(Shown {
            at: at.clone(),
            _session: session,
            _until: until,
        });
        Ok(at)
    }

    fn add(&self, parent: u64, name: String, what: What) -> u64 {
        let mut nodes = lock(&self.nodes);
        nodes.push(Node {
            parent,
            name,
            what,
            inside: None,
            gone: false,
        });
        nodes.len() as u64 + 1
    }

    /// Puts items in a folder. Two of the same name get numbers.
    fn fill(&self, folder: u64, items: Vec<(AccountId, Item)>) -> Vec<u64> {
        let mut names: Vec<String> = Vec::new();
        let mut numbers = Vec::new();
        for (account, item) in items {
            if !matches!(item.kind, Kind::File | Kind::Folder) {
                continue;
            }
            let mut name = local_name(&item.name);
            if names.contains(&name.to_lowercase()) {
                name = numbered(&name, item.is_folder(), |name| {
                    names.iter().any(|one| one == name)
                });
            }
            names.push(name.to_lowercase());
            numbers.push(self.add(folder, name, What::Item(account, Box::new(item))));
        }
        let mut nodes = lock(&self.nodes);
        if let Some(node) = usize::try_from(folder - 2)
            .ok()
            .and_then(|at| nodes.get_mut(at))
        {
            node.inside.get_or_insert(numbers.clone());
        }
        numbers
    }

    fn node(&self, number: u64) -> Option<Node> {
        get(&lock(&self.nodes), number).cloned()
    }

    /// What is in a folder now.
    async fn inside(&self, folder: u64) -> Result<Vec<(u64, Node)>, Errno> {
        let node = self.node(folder).ok_or(Errno::ENOENT)?;
        if let (None, What::Item(account, item)) = (&node.inside, &node.what) {
            if !item.is_folder() {
                return Err(Errno::ENOTDIR);
            }
            let listed = async { self.hub.files(account).await?.list(&item.id).await };
            let listed = listed.await.map_err(|problem| failed(&problem))?;
            // Somebody else may have filled it meanwhile; theirs counts.
            if self.node(folder).is_some_and(|node| node.inside.is_none()) {
                let items = listed.into_iter().map(|item| (account.clone(), item));
                self.fill(folder, items.collect());
            }
        }
        let nodes = lock(&self.nodes);
        let inside = get(&nodes, folder).and_then(|node| node.inside.clone());
        let inside = inside.unwrap_or_default().into_iter();
        Ok(inside
            .filter_map(|number| Some((number, get(&nodes, number)?.clone())))
            .filter(|(_, node)| !node.gone)
            .collect())
    }

    async fn find(&self, folder: u64, name: &OsStr) -> Result<(u64, Node), Errno> {
        if folder == TOP {
            let nodes = lock(&self.nodes);
            let found = (2..)
                .zip(&*nodes)
                .find(|(_, node)| node.parent == TOP && OsStr::new(&node.name) == name);
            return found
                .map(|(number, node)| (number, node.clone()))
                .ok_or(Errno::ENOENT);
        }
        let mut inside = self.inside(folder).await?.into_iter();
        inside
            .find(|(_, node)| OsStr::new(&node.name) == name)
            .ok_or(Errno::ENOENT)
    }

    /// Tells the right size from now on. The service can have said another one,
    /// when it doesn't know. Returns how many bytes the file really has.
    fn corrects_size(&self, number: u64, fetch: &Fetch) -> u64 {
        let size = fetch.state.borrow().0;
        let at = usize::try_from(number - 2).unwrap_or(usize::MAX);
        if let Some(Node {
            what: What::Item(_, item),
            ..
        }) = lock(&self.nodes).get_mut(at)
        {
            item.size = Some(size);
        }
        size
    }

    /// The items that were handed out with this one.
    fn together(&self, number: u64) -> Option<(bool, Arc<Mutex<Arrived>>)> {
        let nodes = lock(&self.nodes);
        let mut node = get(&nodes, number)?;
        loop {
            match &node.what {
                What::Together { may_go, arrived } => return Some((*may_go, Arc::clone(arrived))),
                What::Item(..) => node = get(&nodes, node.parent)?,
            }
        }
    }

    /// A program deletes something: it has moved it.
    async fn remove(&self, folder: u64, name: &OsStr, is_folder: bool) -> Result<(), Errno> {
        let (number, node) = self.find(folder, name).await?;
        let What::Item(account, item) = node.what else {
            return Err(Errno::EACCES);
        };
        let (may_go, arrived) = self.together(number).ok_or(Errno::ENOENT)?;
        match (item.is_folder(), is_folder) {
            (true, false) => return Err(Errno::EISDIR),
            (false, true) => return Err(Errno::ENOTDIR),
            (true, true) => {
                if !self.inside(number).await?.is_empty() {
                    return Err(Errno::ENOTEMPTY);
                }
                lock(&arrived).items.insert(item.id.clone());
            }
            // Nobody has it yet.
            (false, false) if !lock(&arrived).items.contains(&item.id) => {
                return Err(Errno::EACCES);
            }
            (false, false) => {}
        }
        let is_whole = matches!(
            self.node(folder),
            Some(Node {
                what: What::Together { .. },
                ..
            })
        );
        if is_whole && may_go {
            let taken = async {
                let files = self.hub.files(&account).await?;
                take_away(&files, &item, &arrived).await
            };
            let result = taken.await;
            let answer = result
                .as_ref()
                .map_or_else(|problem| Err(failed(problem)), |()| Ok(()));
            let _ = self.moved.send(Moved {
                name: item.name,
                result,
            });
            answer?;
        }
        let at = usize::try_from(number - 2).unwrap_or(usize::MAX);
        if let Some(node) = lock(&self.nodes).get_mut(at) {
            node.gone = true;
        }
        Ok(())
    }
}

/// How the system tells it to a program.
fn failed(problem: &Problem) -> Errno {
    match problem {
        Problem::Common(app_core::Problem::Gone) => Errno::ENOENT,
        Problem::Common(app_core::Problem::Offline(_)) => Errno::EHOSTUNREACH,
        _ => Errno::EIO,
    }
}

/// A file on its way. Its content is on disk meanwhile, in a file without a
/// name.
struct Fetch {
    copy: std::fs::File,
    /// How much is here, and how it ended.
    state: watch::Receiver<(u64, Option<Result<(), Errno>>)>,
    /// How much there should be.
    size: u64,
    task: AbortHandle,
}

impl Drop for Fetch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fetch {
    fn start(hub: &Arc<Hub>, account: AccountId, item: &Item) -> std::io::Result<Self> {
        std::fs::create_dir_all(hub.folder())?;
        let copy = tempfile::tempfile_in(hub.folder())?;
        let (tell, state) = watch::channel((0, None));
        let mut keep = Keep {
            copy: copy.try_clone()?,
            tell,
        };
        let (hub, id) = (Arc::clone(hub), item.id.clone());
        let task = tokio::spawn(async move {
            let files = async {
                hub.files(&account)
                    .await?
                    .download(&id, None, &mut keep)
                    .await
            };
            let result = files.await.map_err(|problem| {
                tracing::warn!(%problem, "can't give a file to another program");
                failed(&problem)
            });
            keep.tell.send_modify(|state| state.1 = Some(result));
        });
        Ok(Self {
            copy,
            state,
            size: item.size.unwrap_or(0),
            task: task.abort_handle(),
        })
    }

    /// The bytes from `offset`. The last ones come only once all is known to be
    /// right, so that nobody takes a broken file for whole. The flag tells
    /// whether these are they.
    async fn read(&self, offset: u64, size: u32) -> Result<(Vec<u8>, bool), Errno> {
        let end = offset + u64::from(size);
        let mut state = self.state.clone();
        let is_enough = |(here, ended): &(u64, Option<Result<(), Errno>>)| {
            ended.is_some() || (end <= *here && end < self.size)
        };
        let (here, ended) = state
            .wait_for(is_enough)
            .await
            .map_err(|_| Errno::EIO)?
            .to_owned();
        if let Some(Err(error)) = ended {
            return Err(error);
        }
        let wanted = end.min(here).saturating_sub(offset);
        let mut bytes = vec![0; usize::try_from(wanted).unwrap_or(0)];
        self.copy
            .read_exact_at(&mut bytes, offset)
            .map_err(|_| Errno::EIO)?;
        Ok((bytes, ended.is_some() && end >= here))
    }
}

/// Writes what comes, and tells how much is there.
struct Keep {
    copy: std::fs::File,
    tell: watch::Sender<(u64, Option<Result<(), Errno>>)>,
}

impl AsyncWrite for Keep {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let written = self.copy.write(bytes)?;
        self.tell.send_modify(|state| state.0 += written as u64);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// The folder in memory, for the system.
struct Files {
    inner: Arc<Inner>,
    runtime: Handle,
    owner: (u32, u32),
}

impl Files {
    fn attributes(&self, number: u64, node: Option<&Node>) -> FileAttr {
        attributes(self.owner, number, node)
    }
}

/// As the files should be where they arrive. Nobody else can come here.
fn attributes(owner: (u32, u32), number: u64, node: Option<&Node>) -> FileAttr {
    let item = match node {
        Some(Node {
            what: What::Item(_, item),
            ..
        }) => Some(item),
        _ => None,
    };
    let is_file = item.is_some_and(|item| !item.is_folder());
    let size = item
        .and_then(|item| item.size)
        .filter(|_| is_file)
        .unwrap_or(0);
    let changed = item
        .and_then(|item| u64::try_from(item.changed).ok())
        .unwrap_or(0);
    let changed = UNIX_EPOCH + Duration::from_secs(changed);
    FileAttr {
        ino: INodeNo(number),
        size,
        blocks: size.div_ceil(512),
        atime: changed,
        mtime: changed,
        ctime: changed,
        crtime: changed,
        kind: if is_file {
            FileType::RegularFile
        } else {
            FileType::Directory
        },
        perm: if is_file { 0o644 } else { 0o755 },
        nlink: 1,
        uid: owner.0,
        gid: owner.1,
        rdev: 0,
        blksize: 4096,
        flags: 0,
    }
}

impl Filesystem for Files {
    fn lookup(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let (inner, owner, name) = (Arc::clone(&self.inner), self.owner, name.to_owned());
        self.runtime.spawn(async move {
            match inner.find(folder.0, &name).await {
                Ok((number, node)) => {
                    reply.entry(&TTL, &attributes(owner, number, Some(&node)), Generation(0));
                }
                Err(error) => reply.error(error),
            }
        });
    }

    fn getattr(&self, _: &Request, number: INodeNo, _: Option<FileHandle>, reply: ReplyAttr) {
        let node = self.inner.node(number.0);
        if node.is_none() && number.0 != TOP {
            return reply.error(Errno::ENOENT);
        }
        reply.attr(&TTL, &self.attributes(number.0, node.as_ref()));
    }

    fn readdir(
        &self,
        _: &Request,
        folder: INodeNo,
        _: FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        // What was handed out is found only by who knows its place.
        if folder.0 == TOP {
            return reply.ok();
        }
        let inner = Arc::clone(&self.inner);
        self.runtime.spawn(async move {
            let inside = match inner.inside(folder.0).await {
                Ok(inside) => inside,
                Err(error) => return reply.error(error),
            };
            // By number, so that one that is deleted meanwhile moves no other.
            for (number, node) in inside.into_iter().filter(|(number, _)| *number > offset) {
                let kind = attributes((0, 0), number, Some(&node)).kind;
                if reply.add(INodeNo(number), number, kind, OsString::from(node.name)) {
                    break;
                }
            }
            reply.ok();
        });
    }

    fn open(&self, asks: &Request, number: INodeNo, flags: OpenFlags, _: bool, reply: ReplyOpen) {
        if flags.acc_mode() != OpenAccMode::O_RDONLY {
            return reply.error(Errno::EROFS);
        }
        // They would keep a copy of it, or of a picture of it.
        if crate::readers::saves_copies(asks.pid()) {
            return reply.error(Errno::EACCES);
        }
        let Some(Node {
            what: What::Item(account, item),
            ..
        }) = self.inner.node(number.0)
        else {
            return reply.error(Errno::ENOENT);
        };
        let _runtime = self.runtime.enter();
        match Fetch::start(&self.inner.hub, account, &item) {
            Ok(fetch) => {
                let handle = rand::random();
                lock(&self.inner.open).insert(handle, Arc::new(fetch));
                // Its size may be known only when it is here: the system must
                // not go by the one it was told.
                reply.opened(FileHandle(handle), FopenFlags::FOPEN_DIRECT_IO);
            }
            Err(error) => reply.error(error.into()),
        }
    }

    fn read(
        &self,
        _: &Request,
        number: INodeNo,
        handle: FileHandle,
        offset: u64,
        size: u32,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyData,
    ) {
        let Some(fetch) = lock(&self.inner.open).get(&handle.0).cloned() else {
            return reply.error(Errno::EBADF);
        };
        let inner = Arc::clone(&self.inner);
        self.runtime.spawn(async move {
            match fetch.read(offset, size).await {
                Ok((bytes, is_last)) => {
                    let real = if is_last {
                        inner.corrects_size(number.0, &fetch)
                    } else {
                        fetch.size
                    };
                    if real > fetch.size {
                        // A program that reads only as much as it was told would
                        // take a part for the whole. It is right the next time.
                        return reply.error(Errno::EIO);
                    }
                    // With fewer bytes than it was told, a program just comes to
                    // the end: all that there is has arrived. But it may think
                    // that something is missing, so the original can't go yet.
                    if is_last
                        && real == fetch.size
                        && let Some((_, arrived)) = inner.together(number.0)
                        && let Some(Node {
                            what: What::Item(_, item),
                            ..
                        }) = inner.node(number.0)
                    {
                        lock(&arrived).items.insert(item.id);
                    }
                    reply.data(&bytes);
                }
                Err(error) => reply.error(error),
            }
        });
    }

    fn release(
        &self,
        _: &Request,
        _: INodeNo,
        handle: FileHandle,
        _: OpenFlags,
        _: Option<LockOwner>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        lock(&self.inner.open).remove(&handle.0);
        reply.ok();
    }

    fn unlink(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        self.remove(folder, name, false, reply);
    }

    fn rmdir(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        self.remove(folder, name, true, reply);
    }
}

impl Files {
    fn remove(&self, folder: INodeNo, name: &OsStr, is_folder: bool, reply: ReplyEmpty) {
        let (inner, name) = (Arc::clone(&self.inner), name.to_owned());
        self.runtime.spawn(async move {
            match inner.remove(folder.0, &name, is_folder).await {
                Ok(()) => reply.ok(),
                Err(error) => reply.error(error),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use accounts_client::{Accounts, App};

    use super::*;
    use crate::testing::{Samples, item};
    use crate::{Content, DriveService, ItemId};

    /// Made-up files that are handed out under a folder.
    fn handed(at: &Path) -> (Handed, Arc<Samples>, AccountId) {
        let accounts = Accounts::at(&at.join("none"), App::Drive);
        let hub = Hub::new(accounts, at.join("data"));
        let (samples, account) = (Arc::new(Samples::default()), AccountId("one".to_owned()));
        hub.put(&account, samples.clone());
        (
            Handed::new(Arc::new(hub), &at.join("open")),
            samples,
            account,
        )
    }

    async fn add(files: &Samples, folder: &ItemId, name: &str) -> Item {
        let content = Content {
            reader: Box::new(std::io::Cursor::new(name.as_bytes().to_vec())),
            size: name.len() as u64,
            modified: UNIX_EPOCH,
            way: None,
        };
        files.upload(folder, name, content).await.expect("adds")
    }

    /// What a program does, which may wait for what this one answers.
    async fn program<T: Send + 'static>(does: impl FnOnce() -> T + Send + 'static) -> T {
        let done = tokio::task::spawn_blocking(does);
        let done = tokio::time::timeout(Duration::from_secs(20), done).await;
        done.expect("is answered").expect("ends")
    }

    fn gone(files: &Samples) -> Vec<ItemId> {
        files.left_trash.lock().expect("is free").clone()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_moves_a_folder_away() {
        let at = tempfile::tempdir().expect("a folder");
        let (handed, files, account) = handed(at.path());
        let trip = files.create_folder(&files.top(), "trip").await;
        let trip = trip.expect("makes");
        add(&files, &trip.id, "a.txt").await;
        let mut moved = handed.watch();
        let places = handed.hand_out(&[(account, trip.clone())], true);
        let place = places.expect("hands out").remove(0);
        assert!(place.ends_with("trip"));
        let top = place.ancestors().nth(2).expect("is in it").to_owned();
        program(move || {
            // Nobody finds it who doesn't know its place.
            assert_eq!(std::fs::read_dir(top).expect("lists").count(), 0);
            let file = place.join("a.txt");
            // Nothing goes that nobody has read.
            assert!(std::fs::remove_file(&file).is_err());
            assert!(std::fs::remove_dir(&place).is_err());
            assert!(std::fs::write(&file, "other").is_err());
            assert_eq!(file.metadata().expect("is there").len(), 5);
            assert_eq!(std::fs::read(&file).expect("reads"), b"a.txt");
            std::fs::remove_file(&file).expect("deletes");
            assert!(!file.exists());
            std::fs::remove_dir(&place).expect("deletes");
            assert!(!place.exists());
        })
        .await;
        let told = moved.recv().await.expect("tells");
        assert_eq!((told.name.as_str(), told.result), ("trip", Ok(())));
        assert_eq!(gone(&files), [trip.id]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_comes_into_a_folder_meanwhile_stays() {
        let at = tempfile::tempdir().expect("a folder");
        let (handed, files, account) = handed(at.path());
        let trip = files.create_folder(&files.top(), "trip").await;
        let trip = trip.expect("makes");
        let first = add(&files, &trip.id, "a.txt").await;
        let places = handed.hand_out(&[(account, trip.clone())], true);
        let place = places.expect("hands out").remove(0);
        let file = place.join("a.txt");
        program(move || {
            std::fs::read(&file).expect("reads");
            std::fs::remove_file(&file).expect("deletes");
        })
        .await;
        add(&files, &trip.id, "late.txt").await;
        program(move || std::fs::remove_dir(place).expect("deletes")).await;
        assert_eq!(gone(&files), [first.id]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn copies_leave_the_originals() {
        let at = tempfile::tempdir().expect("a folder");
        let (handed, files, account) = handed(at.path());
        let one = add(&files, &files.top(), "a.txt").await;
        let other = Item {
            id: ItemId::new("added", "other"),
            ..one.clone()
        };
        let plans = item("Plans", Kind::Document);
        let items = [one, other, plans].map(|item| (account.clone(), item));
        let places = handed.hand_out(&items, false).expect("hands out");
        let names: Vec<_> = places
            .iter()
            .filter_map(|place| place.file_name())
            .collect();
        // Online documents are no files, and no two have the same place.
        assert_eq!(names, ["a.txt", "a (2).txt"]);
        let place = places[0].clone();
        program(move || {
            std::fs::read(&place).expect("reads");
            std::fs::remove_file(&place).expect("is told so");
            assert!(!place.exists());
        })
        .await;
        // The user may decide for copies on the way.
        let trip = files.create_folder(&files.top(), "trip").await;
        let trip = trip.expect("makes");
        let places = handed.hand_out(&[(account, trip)], true);
        let places = places.expect("hands out");
        handed.keep(&places);
        program(move || std::fs::remove_dir(&places[0]).expect("is told so")).await;
        assert!(gone(&files).is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_wrong_size_is_corrected() {
        let at = tempfile::tempdir().expect("a folder");
        let (handed, files, account) = handed(at.path());
        let one = add(&files, &files.top(), "a.txt").await;
        for (told, is_less) in [(Some(700_000), true), (Some(2), false), (None, false)] {
            let one = Item {
                size: told,
                ..one.clone()
            };
            let places = handed.hand_out(&[(account.clone(), one)], true);
            let place = places.expect("hands out").remove(0);
            program(move || {
                let first = std::fs::read(&place);
                if is_less {
                    // All there is, and then the end: no program waits for more.
                    assert_eq!(first.expect("reads"), b"a.txt");
                } else {
                    assert!(first.is_err());
                }
                assert!(std::fs::remove_file(&place).is_err());
                assert_eq!(place.metadata().expect("is there").len(), 5);
                assert_eq!(std::fs::read(&place).expect("reads"), b"a.txt");
            })
            .await;
        }
        assert!(gone(&files).is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_broken_download_never_looks_whole() {
        let at = tempfile::tempdir().expect("a folder");
        let (handed, files, account) = handed(at.path());
        let one = add(&files, &files.top(), "a.txt").await;
        // Nobody has it any more.
        files.added.lock().expect("is free").clear();
        let places = handed.hand_out(&[(account, one)], true);
        let place = places.expect("hands out").remove(0);
        program(move || {
            use std::io::Read;
            let mut file = std::fs::File::open(&place).expect("opens");
            let mut text = Vec::new();
            assert!(file.read_to_end(&mut text).is_err());
            assert!(std::fs::remove_file(&place).is_err());
        })
        .await;
        assert!(gone(&files).is_empty());
    }
}
