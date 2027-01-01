//! Uploads, downloads and copies: a few at a time, each with its progress, and
//! each can be paused, cancelled and tried again.

use std::collections::HashSet;
use std::io::Seek;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use accounts_client::AccountId;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::{Semaphore, watch};
use tokio::task::AbortHandle;

use crate::files::{free_path, local_name, numbered};
use crate::opened::{Opened, Opener};
use crate::{Content, DriveService, Hub, Item, ItemId, Kind, Problem};

/// How many transfers run at once. The account's own limits come on top.
const AT_ONCE: usize = 3;

/// What to do when a name is taken where a file goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IfTaken {
    /// Stop with [`Problem::NameTaken`], so that the user can say.
    #[default]
    Ask,
    /// Give the new file a number.
    KeepBoth,
    /// Make it a new version of the file that is there.
    Replace,
    /// Leave the new file out.
    Skip,
}

/// Something to transfer.
#[derive(Clone, Debug)]
pub enum Job {
    /// A file or folder on this computer, into a folder of an account.
    Upload {
        /// The file or folder.
        from: PathBuf,
        /// The account.
        account: AccountId,
        /// The folder there.
        folder: ItemId,
        /// If a file of that name is there.
        if_taken: IfTaken,
    },
    /// An item, into a folder on this computer. Nothing there is replaced.
    Download {
        /// The account.
        account: AccountId,
        /// The item.
        item: Item,
        /// An older version of it.
        version: Option<String>,
        /// The folder.
        to: PathBuf,
    },
    /// A file, to look at in the user's program for it. The copy on this
    /// computer is deleted when that program has closed it.
    Open {
        /// The account.
        account: AccountId,
        /// The file.
        item: Item,
        /// An older version of it.
        version: Option<String>,
    },
    /// An item, into a folder of the same or another account.
    Copy {
        /// The account it is in.
        account: AccountId,
        /// The item.
        item: Item,
        /// The account it goes to.
        to: AccountId,
        /// The folder there.
        folder: ItemId,
        /// If a file of that name is there.
        if_taken: IfTaken,
        /// Move the original to the trash once everything is copied.
        then_trash: bool,
    },
}

impl Job {
    fn name(&self) -> String {
        match self {
            Self::Upload { from, .. } => from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Self::Download { item, .. } | Self::Open { item, .. } | Self::Copy { item, .. } => {
                item.name.clone()
            }
        }
    }

    fn set_if_taken(&mut self, choice: IfTaken) {
        match self {
            Self::Upload { if_taken, .. } | Self::Copy { if_taken, .. } => *if_taken = choice,
            Self::Download { .. } | Self::Open { .. } => {}
        }
    }
}

/// How a transfer is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// It waits for others to finish.
    Waiting,
    /// It runs.
    Running,
    /// The user paused it.
    Paused,
    /// It is done.
    Done,
    /// The file is on this computer while a program has it open. Then the
    /// transfer goes off the list.
    Open,
    /// It stopped. What is done stays done when it is tried again.
    Failed(Problem),
    /// The user cancelled it.
    Cancelled,
}

impl Status {
    /// Whether nothing more happens unless the user does something.
    #[must_use]
    pub fn is_over(&self) -> bool {
        matches!(
            self,
            Self::Done | Self::Open | Self::Failed(_) | Self::Cancelled
        )
    }
}

/// A transfer, as shown to the user.
#[derive(Clone, Debug)]
pub struct Transfer {
    /// Which one.
    pub id: u64,
    /// What is transferred.
    pub job: Job,
    /// The name of what is transferred.
    pub name: String,
    /// Bytes done.
    pub done: u64,
    /// Bytes in all, as far as known.
    pub total: u64,
    /// How it is doing.
    pub status: Status,
    /// Something the user should know although it went well.
    pub note: Option<String>,
    /// Where a download is now.
    pub result: Option<PathBuf>,
}

impl Transfer {
    /// How much is done, from 0 to 100.
    #[must_use]
    pub fn percent(&self) -> u8 {
        if matches!(self.status, Status::Done | Status::Open) {
            return 100;
        }
        let percent = (self.done * 100).checked_div(self.total).unwrap_or(0);
        u8::try_from(percent.min(99)).unwrap_or(99)
    }
}

/// Counts bytes, and holds them back while paused.
#[derive(Default)]
struct Meter {
    done: AtomicU64,
    total: AtomicU64,
    paused: AtomicBool,
    waiting: Mutex<Vec<Waker>>,
    changed: Option<watch::Sender<u64>>,
}

impl Meter {
    fn add(&self, bytes: usize) {
        self.done
            .fetch_add(u64::try_from(bytes).unwrap_or(0), Ordering::Relaxed);
        self.tell();
    }

    fn tell(&self) {
        if let Some(changed) = &self.changed {
            changed.send_modify(|count| *count += 1);
        }
    }

    fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::SeqCst);
        if !on {
            for waker in lock(&self.waiting).drain(..) {
                waker.wake();
            }
        }
    }

    fn poll(&self, cx: &Context<'_>) -> Poll<()> {
        if !self.paused.load(Ordering::SeqCst) {
            return Poll::Ready(());
        }
        lock(&self.waiting).push(cx.waker().clone());
        // It may have been let go in between.
        if self.paused.load(Ordering::SeqCst) {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    }

    async fn unpaused(&self) {
        std::future::poll_fn(|cx| self.poll(cx)).await;
    }
}

struct Metered<T> {
    inner: T,
    meter: Arc<Meter>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Metered<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        std::task::ready!(self.meter.poll(cx));
        let before = buf.filled().len();
        std::task::ready!(Pin::new(&mut self.inner).poll_read(cx, buf))?;
        self.meter.add(buf.filled().len() - before);
        Poll::Ready(Ok(()))
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Metered<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        std::task::ready!(self.meter.poll(cx));
        let written = std::task::ready!(Pin::new(&mut self.inner).poll_write(cx, buf))?;
        self.meter.add(written);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

struct Entry {
    shown: Transfer,
    meter: Arc<Meter>,
    /// The parts that are done, so that trying again leaves them out.
    finished: Arc<Mutex<HashSet<String>>>,
    task: Option<AbortHandle>,
}

struct Inner {
    hub: Arc<Hub>,
    opener: Opener,
    entries: Mutex<Vec<Entry>>,
    changed: watch::Sender<u64>,
    places: Semaphore,
    next: AtomicU64,
}

/// The transfers of the app.
#[derive(Clone)]
pub struct Transfers(Arc<Inner>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Transfers {
    /// No transfers yet.
    #[must_use]
    pub fn new(hub: Arc<Hub>) -> Self {
        Self::with(hub, Opener::of_user())
    }

    /// No transfers yet, with another way to open files.
    #[must_use]
    pub fn with(hub: Arc<Hub>, opener: Opener) -> Self {
        Self(Arc::new(Inner {
            hub,
            opener,
            entries: Mutex::default(),
            changed: watch::Sender::new(0),
            places: Semaphore::new(AT_ONCE),
            next: AtomicU64::new(1),
        }))
    }

    /// All transfers, oldest first.
    #[must_use]
    pub fn list(&self) -> Vec<Transfer> {
        let entries = lock(&self.0.entries);
        entries
            .iter()
            .map(|entry| {
                let mut shown = entry.shown.clone();
                shown.done = entry.meter.done.load(Ordering::Relaxed);
                shown.total = entry.meter.total.load(Ordering::Relaxed);
                let paused = entry.meter.paused.load(Ordering::Relaxed);
                if paused && !shown.status.is_over() {
                    shown.status = Status::Paused;
                }
                shown
            })
            .collect()
    }

    /// Tells when any transfer changed.
    #[must_use]
    pub fn watch(&self) -> watch::Receiver<u64> {
        self.0.changed.subscribe()
    }

    /// Starts a transfer and returns its ID.
    #[must_use]
    pub fn start(&self, job: Job) -> u64 {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        let entry = Entry {
            shown: Transfer {
                id,
                name: job.name(),
                job,
                done: 0,
                total: 0,
                status: Status::Waiting,
                note: None,
                result: None,
            },
            meter: Arc::default(),
            finished: Arc::default(),
            task: None,
        };
        lock(&self.0.entries).push(entry);
        self.run(id);
        id
    }

    /// Waits until a transfer is over and returns how it went.
    pub async fn wait(&self, id: u64) -> Option<Transfer> {
        let mut changed = self.watch();
        loop {
            let found = self.list().into_iter().find(|transfer| transfer.id == id)?;
            if found.status.is_over() {
                return Some(found);
            }
            changed.changed().await.ok()?;
        }
    }

    /// Holds a transfer, or lets it go on.
    pub fn pause(&self, id: u64, on: bool) {
        self.change(id, |entry| entry.meter.pause(on));
    }

    /// Stops a transfer. Files that are done stay. One that was to open a file
    /// goes off the list: opening the file again is as easy.
    pub fn cancel(&self, id: u64) {
        let mut opens = false;
        self.change(id, |entry| {
            if entry.shown.status.is_over() {
                return;
            }
            if let Some(task) = entry.task.take() {
                task.abort();
            }
            entry.shown.status = Status::Cancelled;
            opens = matches!(entry.shown.job, Job::Open { .. });
        });
        if opens {
            self.remove(id);
        }
    }

    /// Runs a transfer that stopped again, for what isn't done yet. `if_taken`
    /// is the user's answer when a name was taken.
    pub fn try_again(&self, id: u64, if_taken: Option<IfTaken>) {
        let mut run = false;
        self.change(id, |entry| {
            if !matches!(entry.shown.status, Status::Failed(_) | Status::Cancelled) {
                return;
            }
            if let Some(choice) = if_taken {
                entry.shown.job.set_if_taken(choice);
            }
            entry.shown.status = Status::Waiting;
            run = true;
        });
        if run {
            self.run(id);
        }
    }

    /// Takes the transfers that are done or cancelled off the list.
    pub fn clear(&self) {
        lock(&self.0.entries)
            .retain(|entry| !matches!(entry.shown.status, Status::Done | Status::Cancelled));
        self.tell();
    }

    fn remove(&self, id: u64) {
        lock(&self.0.entries).retain(|entry| entry.shown.id != id);
        self.tell();
    }

    fn change(&self, id: u64, change: impl FnOnce(&mut Entry)) {
        if let Some(entry) = lock(&self.0.entries).iter_mut().find(|e| e.shown.id == id) {
            change(entry);
        }
        self.tell();
    }

    fn tell(&self) {
        self.0.changed.send_modify(|count| *count += 1);
    }

    fn run(&self, id: u64) {
        let transfers = self.clone();
        let mut entries = lock(&self.0.entries);
        let Some(entry) = entries.iter_mut().find(|e| e.shown.id == id) else {
            return;
        };
        let meter = Arc::new(Meter {
            changed: Some(self.0.changed.clone()),
            ..Meter::default()
        });
        entry.meter = Arc::clone(&meter);
        let finished = Arc::clone(&entry.finished);
        let job = entry.shown.job.clone();
        let task = tokio::spawn(async move {
            let place = transfers.0.places.acquire().await;
            meter.unpaused().await;
            transfers.change(id, |entry| entry.shown.status = Status::Running);
            let mut work = Work {
                hub: Arc::clone(&transfers.0.hub),
                opener: transfers.0.opener.clone(),
                meter,
                finished,
                problems: Vec::new(),
                documents: 0,
                result: None,
                opened: None,
            };
            let ended = work.run(job).await;
            drop(place);
            let opened = work.opened.take();
            transfers.change(id, |entry| {
                entry.shown.status = match work.ended(ended) {
                    Ok(()) if opened.is_some() => Status::Open,
                    Ok(()) => Status::Done,
                    Err(problem) => Status::Failed(problem),
                };
                entry.shown.note = work.note();
                entry.shown.result = work.result;
            });
            if let Some(opened) = opened {
                match opened.closed().await {
                    Ok(()) => transfers.remove(id),
                    Err(problem) => transfers.change(id, |entry| {
                        entry.shown.status = Status::Failed(problem);
                    }),
                }
            }
        });
        entry.task = Some(task.abort_handle());
        drop(entries);
        self.tell();
    }
}

/// One run of a job.
struct Work {
    hub: Arc<Hub>,
    opener: Opener,
    meter: Arc<Meter>,
    finished: Arc<Mutex<HashSet<String>>>,
    /// What went wrong with parts of a folder, while the rest went on.
    problems: Vec<(String, Problem)>,
    /// Documents that were left out because they aren't files.
    documents: usize,
    result: Option<PathBuf>,
    opened: Option<Opened>,
}

/// Where a file's content comes from.
enum From {
    Path(PathBuf),
    Open(std::fs::File),
}

/// A file to upload.
struct Source {
    from: From,
    size: u64,
    modified: SystemTime,
    meter: Arc<Meter>,
}

impl Source {
    async fn content(&self) -> Result<Content, Problem> {
        let file = match &self.from {
            From::Path(path) => tokio::fs::File::open(path).await?,
            From::Open(file) => {
                let mut file = file.try_clone()?;
                file.rewind()?;
                tokio::fs::File::from_std(file)
            }
        };
        Ok(Content {
            reader: Box::new(Metered {
                inner: file,
                meter: Arc::clone(&self.meter),
            }),
            size: self.size,
            modified: self.modified,
        })
    }
}

/// Removes an unfinished download, also if the transfer is stopped.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        // Gone already if the download finished.
        let _ = std::fs::remove_file(&self.0);
    }
}

type Files = Arc<dyn DriveService>;

/// Problems that stop everything, not just one file.
fn stops_all(problem: &Problem) -> bool {
    matches!(
        problem,
        Problem::Offline(_) | Problem::Account(_) | Problem::Full | Problem::Cancelled
    )
}

impl Work {
    async fn run(&mut self, job: Job) -> Result<(), Problem> {
        match job {
            Job::Upload {
                from,
                account,
                folder,
                if_taken,
            } => {
                let files = self.hub.files(&account).await?;
                let looked_at = from.clone();
                let total = tokio::task::spawn_blocking(move || local_size(&looked_at))
                    .await
                    .map_err(|error| Problem::Other(error.to_string()))??;
                self.meter.total.store(total, Ordering::Relaxed);
                self.upload(&files, &from, &folder, if_taken).await
            }
            Job::Download {
                account,
                item,
                version,
                to,
            } => {
                let files = self.hub.files(&account).await?;
                self.meter
                    .total
                    .store(item.size.unwrap_or(0), Ordering::Relaxed);
                let path = self
                    .download(&files, &item, version.as_deref(), &to)
                    .await?;
                self.result = path;
                Ok(())
            }
            Job::Open {
                account,
                item,
                version,
            } => {
                let files = self.hub.files(&account).await?;
                self.meter
                    .total
                    .store(item.size.unwrap_or(0), Ordering::Relaxed);
                self.open(&files, &item, version.as_deref()).await
            }
            Job::Copy {
                account,
                item,
                to,
                folder,
                if_taken,
                then_trash,
            } => {
                let from = self.hub.files(&account).await?;
                let target = self.hub.files(&to).await?;
                let same = account == to;
                self.meter
                    .total
                    .store(item.size.unwrap_or(0), Ordering::Relaxed);
                self.copy(&from, &item, &target, &folder, same, if_taken)
                    .await?;
                // Only when nothing at all was left behind.
                if then_trash && self.problems.is_empty() && self.documents == 0 {
                    let results = from.trash(std::slice::from_ref(&item.id)).await?;
                    for (_, result) in results {
                        result?;
                    }
                }
                Ok(())
            }
        }
    }

    fn ended(&mut self, ended: Result<(), Problem>) -> Result<(), Problem> {
        ended?;
        match self.problems.len() {
            0 => Ok(()),
            1 => Err(self.problems.remove(0).1),
            count => {
                // One question for all of them, if that is what it is.
                if self
                    .problems
                    .iter()
                    .all(|(_, problem)| matches!(problem, Problem::NameTaken { .. }))
                {
                    return Err(Problem::NameTaken { existing: None });
                }
                let (name, problem) = &self.problems[0];
                Err(Problem::Other(format!(
                    "{count} files could not be transferred. The first is {name}: {problem}"
                )))
            }
        }
    }

    fn note(&self) -> Option<String> {
        match self.documents {
            0 => None,
            1 => Some("1 document was left out. It opens only in the browser.".to_owned()),
            count => Some(format!(
                "{count} documents were left out. They open only in the browser."
            )),
        }
    }

    fn is_finished(&self, part: &str) -> bool {
        lock(&self.finished).contains(part)
    }

    fn finish(&self, part: String) {
        lock(&self.finished).insert(part);
    }

    /// Notes a problem with one part of a folder and goes on, unless nothing
    /// else would work either.
    fn go_on(&mut self, name: &str, result: Result<(), Problem>) -> Result<(), Problem> {
        match result {
            Ok(()) => Ok(()),
            Err(problem) if stops_all(&problem) => Err(problem),
            Err(problem) => {
                self.problems.push((name.to_owned(), problem));
                Ok(())
            }
        }
    }

    async fn upload(
        &mut self,
        files: &Files,
        from: &Path,
        folder: &ItemId,
        if_taken: IfTaken,
    ) -> Result<(), Problem> {
        let name = from
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Problem::Local("its name can't be read".to_owned()))?
            .to_owned();
        let part = from.to_string_lossy().into_owned();
        let found = tokio::fs::metadata(from).await?;
        if found.is_dir() {
            let made = self.folder(files, folder, &name).await?;
            let mut inside = tokio::fs::read_dir(from).await?;
            while let Some(entry) = inside.next_entry().await? {
                let kind = entry.file_type().await?;
                // A link could lead anywhere, also back up in a circle.
                if kind.is_symlink() || !(kind.is_file() || kind.is_dir()) {
                    continue;
                }
                let uploaded = Box::pin(self.upload(files, &entry.path(), &made, if_taken)).await;
                self.go_on(&entry.file_name().to_string_lossy(), uploaded)?;
            }
            return Ok(());
        }
        if self.is_finished(&part) {
            self.meter.add(usize::try_from(found.len()).unwrap_or(0));
            return Ok(());
        }
        let source = Source {
            from: From::Path(from.to_owned()),
            size: found.len(),
            modified: found.modified()?,
            meter: Arc::clone(&self.meter),
        };
        put(files, folder, &name, if_taken, &source).await?;
        self.finish(part);
        Ok(())
    }

    /// The folder `name` in `parent`: the one that is there, else a new one.
    async fn folder(&self, files: &Files, parent: &ItemId, name: &str) -> Result<ItemId, Problem> {
        match files.create_folder(parent, name).await {
            Ok(made) => Ok(made.id),
            Err(Problem::NameTaken { .. }) => {
                let listed = files.list(parent).await?;
                let there = listed.into_iter().find(|item| item.name == name);
                match there {
                    Some(item) if item.is_folder() => Ok(item.id),
                    there => Err(Problem::NameTaken {
                        existing: there.map(|item| item.id),
                    }),
                }
            }
            Err(problem) => Err(problem),
        }
    }

    /// Returns where the item is now; `None` if it was a document.
    async fn download(
        &mut self,
        files: &Files,
        item: &Item,
        version: Option<&str>,
        to: &Path,
    ) -> Result<Option<PathBuf>, Problem> {
        match item.kind {
            Kind::Document | Kind::Spreadsheet => {
                self.documents += 1;
                return Ok(None);
            }
            Kind::File => return self.download_file(files, item, version, to).await.map(Some),
            Kind::Folder => {}
        }
        // Tried again, it goes on in the folder it made.
        let made = format!("folder {}", item.id);
        let known = lock(&self.finished)
            .iter()
            .find_map(|part| Some(PathBuf::from(part.strip_prefix(&made)?)));
        let folder = if let Some(folder) = known {
            folder
        } else {
            let folder = free_path(to, &local_name(&item.name));
            tokio::fs::create_dir(&folder).await?;
            self.finish(format!("{made}{}", folder.display()));
            folder
        };
        let inside = files.list(&item.id).await?;
        let size: u64 = inside.iter().filter_map(|item| item.size).sum();
        self.meter.total.fetch_add(size, Ordering::Relaxed);
        for item in inside {
            if self.is_finished(&item.id.to_string()) {
                let size = item.size.unwrap_or(0);
                self.meter.add(usize::try_from(size).unwrap_or(0));
                continue;
            }
            let done = Box::pin(self.download(files, &item, None, &folder)).await;
            self.go_on(&item.name, done.map(|_| ()))?;
        }
        Ok(Some(folder))
    }

    async fn download_file(
        &self,
        files: &Files,
        item: &Item,
        version: Option<&str>,
        to: &Path,
    ) -> Result<PathBuf, Problem> {
        let name = local_name(&item.name);
        let part = Part(free_path(to, &format!(".{name}.part")));
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part.0)
            .await?;
        let mut out = Metered {
            inner: file,
            meter: Arc::clone(&self.meter),
        };
        files.download(&item.id, version, &mut out).await?;
        out.flush().await?;
        let file = out.inner.into_std().await;
        if let Ok(changed) = u64::try_from(item.changed) {
            let changed = UNIX_EPOCH + Duration::from_secs(changed);
            file.set_modified(changed)?;
        }
        file.sync_all()?;
        let path = free_path(to, &name);
        tokio::fs::rename(&part.0, &path).await?;
        self.finish(item.id.to_string());
        Ok(path)
    }

    /// Downloads a file without a name, and opens it once it is whole: only
    /// then is it known that nobody changed it.
    async fn open(
        &mut self,
        files: &Files,
        item: &Item,
        version: Option<&str>,
    ) -> Result<(), Problem> {
        std::fs::create_dir_all(self.hub.folder())?;
        let mut copy = tempfile::tempfile_in(self.hub.folder())?;
        let mut out = Metered {
            inner: tokio::fs::File::from_std(copy.try_clone()?),
            meter: Arc::clone(&self.meter),
        };
        files.download(&item.id, version, &mut out).await?;
        out.flush().await?;
        copy.rewind()?;
        self.opened = Some(self.opener.open(&item.name, copy).await?);
        Ok(())
    }

    async fn copy(
        &mut self,
        from: &Files,
        item: &Item,
        to: &Files,
        folder: &ItemId,
        same: bool,
        if_taken: IfTaken,
    ) -> Result<(), Problem> {
        if item.is_folder() {
            // Listed before the copy is made: it may go into itself.
            let inside = from.list(&item.id).await?;
            let made = self.folder(to, folder, &item.name).await?;
            let size: u64 = inside.iter().filter_map(|item| item.size).sum();
            self.meter.total.fetch_add(size, Ordering::Relaxed);
            for item in inside {
                if same && item.id == made {
                    continue;
                }
                let done = Box::pin(self.copy(from, &item, to, &made, same, if_taken)).await;
                self.go_on(&item.name, done)?;
            }
            return Ok(());
        }
        let part = item.id.to_string();
        let size = item.size.unwrap_or(0);
        if self.is_finished(&part) {
            self.meter.add(usize::try_from(size).unwrap_or(0));
            return Ok(());
        }
        self.meter.unpaused().await;
        if same {
            self.copy_inside(from, item, folder, if_taken).await?;
            self.meter.add(usize::try_from(size).unwrap_or(0));
        } else if item.kind == Kind::File {
            self.copy_across(from, item, to, folder, if_taken).await?;
        } else {
            self.documents += 1;
            return Ok(());
        }
        self.finish(part);
        Ok(())
    }

    /// Copies a file inside an account: the service does the work.
    async fn copy_inside(
        &self,
        files: &Files,
        item: &Item,
        folder: &ItemId,
        if_taken: IfTaken,
    ) -> Result<(), Problem> {
        // A copy next to the original always gets a number.
        let beside = item.parent.as_ref() == Some(folder);
        let choice = if beside { IfTaken::KeepBoth } else { if_taken };
        match choice {
            IfTaken::Skip if find(files, folder, &item.name).await?.is_some() => return Ok(()),
            IfTaken::KeepBoth => {
                let name = free_name(files, folder, &item.name).await?;
                files.copy_file(&item.id, folder, &name).await?;
            }
            IfTaken::Replace if find(files, folder, &item.name).await?.is_some() => {
                self.copy_across(files, item, files, folder, choice).await?;
            }
            _ => {
                files.copy_file(&item.id, folder, &item.name).await?;
            }
        }
        Ok(())
    }

    /// Copies a file through this computer. The content is on disk meanwhile,
    /// in a file without a name, so that it is checked before it is uploaded.
    async fn copy_across(
        &self,
        from: &Files,
        item: &Item,
        to: &Files,
        folder: &ItemId,
        if_taken: IfTaken,
    ) -> Result<(), Problem> {
        std::fs::create_dir_all(self.hub.folder())?;
        let file = tempfile::tempfile_in(self.hub.folder())?;
        let mut out = tokio::fs::File::from_std(file.try_clone()?);
        from.download(&item.id, None, &mut out).await?;
        out.flush().await?;
        let size = file.metadata()?.len();
        let changed = u64::try_from(item.changed).unwrap_or(0);
        let modified = UNIX_EPOCH + Duration::from_secs(changed);
        let source = Source {
            from: From::Open(file),
            size,
            modified,
            meter: Arc::clone(&self.meter),
        };
        put(to, folder, &item.name, if_taken, &source).await
    }
}

async fn find(files: &Files, folder: &ItemId, name: &str) -> Result<Option<Item>, Problem> {
    let listed = files.list(folder).await?;
    Ok(listed.into_iter().find(|item| item.name == name))
}

/// `name`, or the first number of it that is free in `folder`.
async fn free_name(files: &Files, folder: &ItemId, name: &str) -> Result<String, Problem> {
    let listed = files.list(folder).await?;
    let taken: HashSet<&str> = listed.iter().map(|item| item.name.as_str()).collect();
    if !taken.contains(name) {
        return Ok(name.to_owned());
    }
    Ok((2..=u32::MAX)
        .map(|number| numbered(name, number))
        .find(|name| !taken.contains(name.as_str()))
        .expect("there are more numbers than files"))
}

/// Uploads a file under `name`, or does what `if_taken` says.
async fn put(
    files: &Files,
    folder: &ItemId,
    name: &str,
    if_taken: IfTaken,
    source: &Source,
) -> Result<(), Problem> {
    let there = match if_taken {
        IfTaken::Ask => None,
        _ => find(files, folder, name).await?,
    };
    match (there, if_taken) {
        (Some(_), IfTaken::Skip) => Ok(()),
        (Some(there), IfTaken::Replace) if there.kind == Kind::File => {
            files
                .upload_version(&there.id, source.content().await?)
                .await
        }
        (Some(_), IfTaken::KeepBoth) => {
            let name = free_name(files, folder, name).await?;
            files.upload(folder, &name, source.content().await?).await?;
            Ok(())
        }
        (Some(there), _) => Err(Problem::NameTaken {
            existing: Some(there.id),
        }),
        (None, _) => {
            files.upload(folder, name, source.content().await?).await?;
            Ok(())
        }
    }
}

/// The size of a file, or of every file in a folder.
fn local_size(path: &Path) -> std::io::Result<u64> {
    let found = std::fs::metadata(path)?;
    if !found.is_dir() {
        return Ok(found.len());
    }
    let mut size = 0;
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_symlink() {
            size += local_size(&entry.path())?;
        }
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use accounts_client::{Accounts, App};

    use super::*;
    use crate::testing::{Samples, item};

    /// Transfers of made-up files, with this script as Drive's program.
    fn with(folder: &Path, script: &str) -> Transfers {
        let program = folder.join("drive");
        std::fs::write(&program, format!("#!/bin/sh\n{script}")).expect("writes");
        let may_run = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&program, may_run).expect("may run");
        let accounts = Accounts::at(&folder.join("none"), App::Drive);
        let hub = Hub::new(accounts, folder.join("data"));
        let account = AccountId("one".to_owned());
        hub.put(&account, Arc::new(Samples::default()));
        Transfers::with(Arc::new(hub), Opener::at(folder, Some(program)))
    }

    fn notes() -> Job {
        Job::Open {
            account: AccountId("one".to_owned()),
            item: item("notes.txt", Kind::File),
            version: None,
        }
    }

    #[tokio::test]
    async fn a_file_is_here_only_while_it_is_open() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let transfers = with(
            at,
            "cd \"$2\"; cat > got; echo \"$1 $3\" > asked; echo ready\n\
             while [ ! -e close ]; do sleep .02; done",
        );
        let id = transfers.start(notes());
        let open = transfers.wait(id).await.expect("is there");
        assert_eq!(open.status, Status::Open);
        assert_eq!(open.percent(), 100);
        assert_eq!(
            std::fs::read_to_string(at.join("asked")).expect("reads"),
            "opened notes.txt\n"
        );
        assert!(at.join("got").metadata().expect("is there").len() > 1000);
        // The copy itself has no name.
        assert_eq!(
            std::fs::read_dir(at.join("data")).expect("lists").count(),
            0
        );
        // Neither of these ends what the user's program shows.
        transfers.cancel(id);
        transfers.try_again(id, None);
        transfers.clear();
        assert_eq!(transfers.list()[0].status, Status::Open);
        std::fs::write(at.join("close"), "").expect("closes");
        assert!(transfers.gone(id).await);
    }

    #[tokio::test]
    async fn it_is_told_why_a_file_can_not_be_opened() {
        let folder = tempfile::tempdir().expect("a folder");
        let transfers = with(folder.path(), "exit 1");
        let id = transfers.start(notes());
        let over = transfers.wait(id).await.expect("is there");
        assert!(
            matches!(&over.status, Status::Failed(problem) if problem.to_string().contains("fuse3")),
            "{over:?}"
        );
        let transfers = with(folder.path(), "echo ready; exit 3");
        let id = transfers.start(notes());
        let mut changed = transfers.watch();
        while !matches!(transfers.list()[0].status, Status::Failed(_)) {
            changed.changed().await.expect("goes on");
        }
        let over = transfers.wait(id).await.expect("is there");
        assert!(format!("{over:?}").contains("no program"), "{over:?}");
    }

    impl Transfers {
        /// Waits until a transfer is off the list.
        async fn gone(&self, id: u64) -> bool {
            let mut changed = self.watch();
            while self.list().iter().any(|transfer| transfer.id == id) {
                if changed.changed().await.is_err() {
                    return false;
                }
            }
            true
        }
    }
}
