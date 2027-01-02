//! Uploads, downloads and copies: a few at a time, each with its progress, and
//! each can be paused, cancelled and tried again.

use std::collections::{HashMap, HashSet};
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
use crate::keeper::rule_of;
use crate::opened::{Opened, Opener};
use crate::{
    Choices, Content, DriveService, Hub, Item, ItemId, Kept, Kind, OnItsWay, Problem, Rules,
};

/// How many transfers run at once. The account's own limits come on top.
const AT_ONCE: usize = 3;
/// How many of them may be copies that stay here: what the user does goes first.
const KEEPS: usize = AT_ONCE - 1;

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
        /// Delete it here once everything is uploaded. What changed meanwhile
        /// stays.
        then_delete: bool,
    },
    /// An item, into a folder on this computer.
    Download {
        /// The account.
        account: AccountId,
        /// The item.
        item: Item,
        /// An older version of it.
        version: Option<String>,
        /// The folder.
        to: PathBuf,
        /// If a file of that name is there.
        if_taken: IfTaken,
        /// Put a folder's content into the folder of that name, if there is
        /// one.
        merge: bool,
        /// Move the original to the trash once everything is here.
        then_trash: bool,
    },
    /// A file, to look at in the user's program for it. Its rule says whether
    /// the copy on this computer is deleted when that program has closed it.
    Open {
        /// The account.
        account: AccountId,
        /// The file.
        item: Item,
        /// An older version of it.
        version: Option<String>,
    },
    /// A file, to have it on this computer. Then the transfer goes off the
    /// list.
    Keep {
        /// The account.
        account: AccountId,
        /// The file.
        item: Item,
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
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Upload { from, .. } => from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Self::Download { item, .. }
            | Self::Open { item, .. }
            | Self::Keep { item, .. }
            | Self::Copy { item, .. } => item.name.clone(),
        }
    }

    fn set_if_taken(&mut self, choice: IfTaken) {
        match self {
            Self::Upload { if_taken, .. }
            | Self::Download { if_taken, .. }
            | Self::Copy { if_taken, .. } => *if_taken = choice,
            Self::Open { .. } | Self::Keep { .. } => {}
        }
    }

    /// Whether the user wants to be asked when a name is taken.
    fn asks(&self) -> bool {
        matches!(
            self,
            Self::Upload { if_taken, .. }
            | Self::Download { if_taken, .. }
            | Self::Copy { if_taken, .. } if *if_taken == IfTaken::Ask
        )
    }

    /// Whether the original goes.
    #[must_use]
    pub fn moves(&self) -> bool {
        match self {
            Self::Upload { then_delete, .. } => *then_delete,
            Self::Download { then_trash, .. } | Self::Copy { then_trash, .. } => *then_trash,
            Self::Open { .. } | Self::Keep { .. } => false,
        }
    }

    /// Whether it makes a copy of this file that stays.
    fn keeps(&self, of: &AccountId, id: &ItemId) -> bool {
        matches!(self, Self::Keep { account, item } if account == of && item.id == *id)
    }

    /// The file whose copy on this computer it uses.
    fn uses(&self) -> Option<(&AccountId, &Item)> {
        match self {
            Self::Open {
                account,
                item,
                version: None,
            }
            | Self::Keep { account, item } => Some((account, item)),
            _ => None,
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
    /// The first of those that were started together with it.
    pub batch: u64,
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
    /// Whether it is done and nothing came of it: it is there already, or it
    /// is no file.
    pub left_out: bool,
    /// Where a download is now.
    pub result: Option<PathBuf>,
}

impl Transfer {
    /// Whether the user must say what to do, because a name is taken.
    #[must_use]
    pub fn is_taken(&self) -> bool {
        matches!(self.status, Status::Failed(Problem::NameTaken { .. }))
    }

    /// The size of the file it is about, as far as known.
    pub(crate) fn job_size(&self) -> u64 {
        let used = self.job.uses();
        used.and_then(|(_, item)| item.size).unwrap_or(0)
    }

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

/// Counts what the service has received of one file: it is read much faster
/// than it is sent.
struct Sending {
    meter: Arc<Meter>,
    received: AtomicU64,
}

impl OnItsWay for Sending {
    fn poll_may_go(&self, cx: &mut Context<'_>) -> Poll<()> {
        self.meter.poll(cx)
    }

    fn received(&self, bytes: u64) {
        self.received.fetch_add(bytes, Ordering::Relaxed);
        self.meter.add(usize::try_from(bytes).unwrap_or(0));
    }
}

/// Holds a file back while paused.
struct Held<T> {
    inner: T,
    meter: Arc<Meter>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Held<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        std::task::ready!(self.meter.poll(cx));
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

struct Metered<T> {
    inner: T,
    meter: Arc<Meter>,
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

/// What is where it should be, so that the original may go.
#[derive(Default)]
pub(crate) struct Arrived {
    pub(crate) items: HashSet<ItemId>,
    /// Files on this computer, and how each was when it was read.
    files: Vec<(PathBuf, u64, SystemTime)>,
    folders: Vec<PathBuf>,
}

struct Entry {
    shown: Transfer,
    meter: Arc<Meter>,
    /// The parts that are done, so that trying again leaves them out.
    finished: Arc<Mutex<HashSet<String>>>,
    arrived: Arc<Mutex<Arrived>>,
    task: Option<AbortHandle>,
}

/// Held by who downloads a file.
type OneAtATime = Arc<tokio::sync::Mutex<()>>;

struct Inner {
    hub: Arc<Hub>,
    opener: Opener,
    choices: Choices,
    kept: Kept,
    entries: Mutex<Vec<Entry>>,
    /// What the user said once for all that were started together.
    answers: Mutex<HashMap<u64, IfTaken>>,
    changed: watch::Sender<u64>,
    places: Semaphore,
    /// For [`Job::Keep`], before one of the other places.
    keeps: Semaphore,
    /// Each file is downloaded once at a time, if its copy may stay.
    alone: Mutex<HashMap<(AccountId, ItemId), OneAtATime>>,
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
        let (choices, kept) = (Choices::of(hub.folder()), Kept::of(hub.folder()));
        Self::with(hub, Opener::of_user(), choices, kept)
    }

    /// No transfers yet, with another way to open files, and with these choices
    /// and copies.
    #[must_use]
    pub fn with(hub: Arc<Hub>, opener: Opener, choices: Choices, kept: Kept) -> Self {
        Self(Arc::new(Inner {
            hub,
            opener,
            choices,
            kept,
            entries: Mutex::default(),
            answers: Mutex::default(),
            changed: watch::Sender::new(0),
            places: Semaphore::new(AT_ONCE),
            keeps: Semaphore::new(KEEPS),
            alone: Mutex::default(),
            next: AtomicU64::new(1),
        }))
    }

    /// The user's choices, which say what stays on this computer.
    #[must_use]
    pub fn choices(&self) -> &Choices {
        &self.0.choices
    }

    /// The copies that stay on this computer.
    #[must_use]
    pub fn kept(&self) -> &Kept {
        &self.0.kept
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

    /// Starts a transfer and returns its ID. It is 0 if there is nothing to do:
    /// the file is kept here already, or on its way.
    #[must_use]
    pub fn start(&self, job: Job) -> u64 {
        self.start_all([job]).unwrap_or_default()
    }

    /// Starts transfers that belong together, and returns what they are called
    /// together: the ID of the first.
    pub fn start_all(&self, jobs: impl IntoIterator<Item = Job>) -> Option<u64> {
        let mut batch = None;
        for job in jobs {
            if let Job::Keep { account, item } = &job
                && !self.may_keep(account, item)
            {
                continue;
            }
            let id = self.0.next.fetch_add(1, Ordering::Relaxed);
            let batch = *batch.get_or_insert(id);
            let entry = Entry {
                shown: Transfer {
                    id,
                    batch,
                    name: job.name(),
                    job,
                    done: 0,
                    total: 0,
                    status: Status::Waiting,
                    note: None,
                    left_out: false,
                    result: None,
                },
                meter: Arc::default(),
                finished: Arc::default(),
                arrived: Arc::default(),
                task: None,
            };
            lock(&self.0.entries).push(entry);
            self.run(id);
        }
        batch
    }

    /// Whether there is anything to do to keep a file. An earlier try, or an
    /// older version on its way, makes place for it.
    fn may_keep(&self, account: &AccountId, item: &Item) -> bool {
        if self.0.kept.has(account, item) {
            return false;
        }
        let is_coming = self.list().iter().any(|one| {
            one.job.keeps(account, &item.id)
                && !one.status.is_over()
                && matches!(&one.job, Job::Keep { item: there, .. } if there.version == item.version)
        });
        if !is_coming {
            self.stop_keeping(account, &item.id);
        }
        !is_coming
    }

    /// Stops what would keep a file, and takes it off the list.
    pub(crate) fn stop_keeping(&self, account: &AccountId, id: &ItemId) {
        lock(&self.0.entries).retain_mut(|entry| {
            let stops = entry.shown.job.keeps(account, id);
            if stops && let Some(task) = entry.task.take() {
                task.abort();
            }
            !stops
        });
        self.tell();
    }

    /// Whether a program has the file open now.
    pub(crate) fn is_open(&self, account: &AccountId, id: &ItemId) -> bool {
        lock(&self.0.entries).iter().any(|entry| {
            let used = entry.shown.job.uses();
            entry.shown.status == Status::Open
                && used.is_some_and(|(of, item)| of == account && item.id == *id)
        })
    }

    /// Whether it opens a file that is here already.
    fn is_here(&self, job: &Job) -> bool {
        matches!(job, Job::Open { .. })
            && job
                .uses()
                .is_some_and(|(account, item)| self.0.kept.has(account, item))
    }

    /// Waits until nothing else downloads the file.
    async fn alone(&self, job: &Job) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        let (account, item) = job.uses()?;
        if matches!(job, Job::Open { .. }) {
            // The user waits for it now.
            for entry in lock(&self.0.entries).iter() {
                if entry.shown.job.keeps(account, &item.id) {
                    entry.meter.pause(false);
                }
            }
        }
        let file = {
            let mut files = lock(&self.0.alone);
            files.retain(|_, file| Arc::strong_count(file) > 1);
            let file = files.entry((account.clone(), item.id.clone()));
            Arc::clone(file.or_default())
        };
        Some(file.lock_owned().await)
    }

    fn batch(&self, batch: u64) -> Vec<Transfer> {
        let mut all = self.list();
        all.retain(|transfer| transfer.batch == batch);
        all
    }

    /// Stops all that were started together.
    pub fn stop_all(&self, batch: u64) {
        for transfer in self.batch(batch) {
            self.cancel(transfer.id);
        }
    }

    /// Does the same wherever a name is taken, for all that were started
    /// together, also those that find out later.
    pub fn answer_all(&self, batch: u64, choice: IfTaken) {
        lock(&self.0.answers).insert(batch, choice);
        for transfer in self.batch(batch) {
            if matches!(transfer.status, Status::Failed(Problem::NameTaken { .. })) {
                self.try_again(transfer.id, Some(choice));
            }
        }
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
        let arrived = Arc::clone(&entry.arrived);
        let batch = entry.shown.batch;
        let job = entry.shown.job.clone();
        let task = tokio::spawn(async move {
            let keeps = matches!(job, Job::Keep { .. });
            // What is here already waits for nothing.
            let (mut keep, mut alone, mut place) = (None, None, None);
            if keeps {
                keep = Some(transfers.0.keeps.acquire().await);
            }
            if !transfers.is_here(&job) {
                alone = transfers.alone(&job).await;
            }
            if !transfers.is_here(&job) {
                place = Some(transfers.0.places.acquire().await);
            }
            meter.unpaused().await;
            transfers.change(id, |entry| entry.shown.status = Status::Running);
            let mut work = Work {
                hub: Arc::clone(&transfers.0.hub),
                opener: transfers.0.opener.clone(),
                choices: transfers.0.choices.clone(),
                kept: transfers.0.kept.clone(),
                meter,
                finished,
                arrived,
                problems: Vec::new(),
                documents: 0,
                skipped: 0,
                came: 0,
                stays: None,
                result: None,
                opened: None,
            };
            let ended = work.run(job).await;
            drop((place, alone, keep));
            if keeps && ended.is_ok() {
                transfers.remove(id);
                return;
            }
            let opened = work.opened.take();
            let answer = lock(&transfers.0.answers).get(&batch).copied();
            let mut again = false;
            transfers.change(id, |entry| {
                entry.shown.status = match (work.ended(ended), answer) {
                    (Ok(()), _) if opened.is_some() => Status::Open,
                    (Ok(()), _) => Status::Done,
                    (Err(Problem::NameTaken { .. }), Some(answer)) if entry.shown.job.asks() => {
                        entry.shown.job.set_if_taken(answer);
                        again = true;
                        Status::Waiting
                    }
                    (Err(problem), _) => Status::Failed(problem),
                };
                entry.shown.note = work.note();
                entry.shown.left_out = work.came == 0 && work.documents + work.skipped > 0;
                entry.shown.result = work.result;
            });
            if again {
                transfers.run(id);
            }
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
    choices: Choices,
    kept: Kept,
    meter: Arc<Meter>,
    finished: Arc<Mutex<HashSet<String>>>,
    arrived: Arc<Mutex<Arrived>>,
    /// What went wrong with parts of a folder, while the rest went on.
    problems: Vec<(String, Problem)>,
    /// Documents that were left out because they aren't files.
    documents: usize,
    /// Files that were there already and were to be left out.
    skipped: usize,
    /// Files that arrived.
    came: usize,
    /// Why a file on this computer stays although it was to be moved.
    stays: Option<String>,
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
    sending: Arc<Sending>,
}

impl Source {
    fn new(from: From, size: u64, modified: SystemTime, meter: &Arc<Meter>) -> Self {
        let sending = Arc::new(Sending {
            meter: Arc::clone(meter),
            received: AtomicU64::new(0),
        });
        Self {
            from,
            size,
            modified,
            sending,
        }
    }

    /// Counts what the service didn't tell of, once all of it is there.
    fn is_there(&self) {
        let told = self.sending.received.load(Ordering::Relaxed);
        self.sending.received(self.size.saturating_sub(told));
    }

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
            reader: Box::new(Held {
                inner: file,
                meter: Arc::clone(&self.sending.meter),
            }),
            size: self.size,
            modified: self.modified,
            way: Some(Arc::clone(&self.sending) as _),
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

pub(crate) type Files = Arc<dyn DriveService>;

/// Problems that stop everything, not just one file.
fn stops_all(problem: &Problem) -> bool {
    matches!(
        problem,
        Problem::Cancelled
            | Problem::Common(
                app_core::Problem::Offline(_)
                    | app_core::Problem::Account(_)
                    | app_core::Problem::Full
            )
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
                then_delete,
            } => {
                let files = self.hub.files(&account).await?;
                let looked_at = from.clone();
                let total = tokio::task::spawn_blocking(move || local_size(&looked_at))
                    .await
                    .map_err(|error| Problem::other(error.to_string()))??;
                self.meter.total.store(total, Ordering::Relaxed);
                self.upload(&files, &from, &folder, if_taken).await?;
                if then_delete && self.problems.is_empty() {
                    self.delete_here();
                }
                Ok(())
            }
            Job::Download {
                account,
                item,
                version,
                to,
                if_taken,
                merge,
                then_trash,
            } => {
                let files = self.hub.files(&account).await?;
                self.meter
                    .total
                    .store(item.size.unwrap_or(0), Ordering::Relaxed);
                self.result = self
                    .download(&files, &item, version.as_deref(), &to, if_taken, merge)
                    .await?;
                if then_trash && self.problems.is_empty() {
                    take_away(&files, &item, &self.arrived).await?;
                }
                Ok(())
            }
            Job::Open {
                account,
                item,
                version,
            } => {
                self.meter
                    .total
                    .store(item.size.unwrap_or(0), Ordering::Relaxed);
                self.open(&account, &item, version.as_deref()).await
            }
            Job::Keep { account, item } => self.keep(&account, &item).await,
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
                if same && then_trash && item.is_folder() {
                    let mut path = target.above(&folder).await?;
                    path.push(target.item(&folder).await?);
                    if path.iter().any(|above| above.id == item.id) {
                        return Err(Problem::other(
                            "A folder can't be moved into itself.".to_owned(),
                        ));
                    }
                }
                self.meter
                    .total
                    .store(item.size.unwrap_or(0), Ordering::Relaxed);
                self.copy(
                    &from,
                    &item,
                    &target,
                    &folder,
                    Ways {
                        same,
                        if_taken,
                        moves: then_trash,
                    },
                )
                .await?;
                if then_trash && self.problems.is_empty() {
                    take_away(&from, &item, &self.arrived).await?;
                }
                Ok(())
            }
        }
    }

    fn delete_here(&mut self) {
        let arrived = std::mem::take(&mut *lock(&self.arrived));
        if let Some(stays) = delete_arrived(arrived) {
            self.stays = Some(stays);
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
                Err(Problem::other(format!(
                    "{count} files could not be transferred. The first is {name}: {problem}"
                )))
            }
        }
    }

    fn note(&self) -> Option<String> {
        match self.documents {
            0 => self.stays.clone(),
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
            .ok_or_else(|| Problem::local("its name can't be read".to_owned()))?
            .to_owned();
        let part = from.to_string_lossy().into_owned();
        let found = tokio::fs::metadata(from).await?;
        if found.is_dir() {
            let made = self.folder(files, folder, &name).await?;
            {
                let mut arrived = lock(&self.arrived);
                if !arrived.folders.iter().any(|known| known == from) {
                    arrived.folders.push(from.to_owned());
                }
            }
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
            self.came += 1;
            self.meter.add(usize::try_from(found.len()).unwrap_or(0));
            return Ok(());
        }
        let path = From::Path(from.to_owned());
        let source = Source::new(path, found.len(), found.modified()?, &self.meter);
        if put(files, folder, &name, if_taken, &source).await? {
            let file = (from.to_owned(), source.size, source.modified);
            lock(&self.arrived).files.push(file);
            self.came += 1;
        } else {
            self.skipped += 1;
        }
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

    /// Returns where the item is now; `None` if it was left out.
    async fn download(
        &mut self,
        files: &Files,
        item: &Item,
        version: Option<&str>,
        to: &Path,
        if_taken: IfTaken,
        merge: bool,
    ) -> Result<Option<PathBuf>, Problem> {
        match item.kind {
            Kind::Document | Kind::Spreadsheet => {
                self.documents += 1;
                return Ok(None);
            }
            Kind::File => {
                let here = self.download_file(files, item, version, to, if_taken);
                let here = here.await?;
                if here.is_some() {
                    self.came += 1;
                } else {
                    self.skipped += 1;
                }
                return Ok(here);
            }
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
            let name = local_name(&item.name);
            let there = to.join(&name);
            let folder = if merge && there.is_dir() {
                there
            } else if let Some(folder) = place(to, &name, true, if_taken)? {
                tokio::fs::create_dir(&folder).await?;
                folder
            } else {
                self.skipped += 1;
                return Ok(None);
            };
            self.finish(format!("{made}{}", folder.display()));
            folder
        };
        lock(&self.arrived).items.insert(item.id.clone());
        let inside = files.list(&item.id).await?;
        let size: u64 = inside.iter().filter_map(|item| item.size).sum();
        self.meter.total.fetch_add(size, Ordering::Relaxed);
        for item in inside {
            if self.is_finished(&item.id.to_string()) {
                self.came += 1;
                let size = item.size.unwrap_or(0);
                self.meter.add(usize::try_from(size).unwrap_or(0));
                continue;
            }
            let done = self.download(files, &item, None, &folder, if_taken, merge);
            let done = Box::pin(done).await;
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
        if_taken: IfTaken,
    ) -> Result<Option<PathBuf>, Problem> {
        let name = local_name(&item.name);
        if place(to, &name, false, if_taken)?.is_none() {
            self.finish(item.id.to_string());
            return Ok(None);
        }
        let part = Part(free_path(to, &format!(".{name}.part"), false));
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
        // Something may have taken the name meanwhile.
        let Some(path) = place(to, &name, false, if_taken)? else {
            self.finish(item.id.to_string());
            return Ok(None);
        };
        tokio::fs::rename(&part.0, &path).await?;
        self.finish(item.id.to_string());
        lock(&self.arrived).items.insert(item.id.clone());
        Ok(Some(path))
    }

    /// Opens the copy that is here. Else downloads the file, and opens it once
    /// it is whole: only then is it known that nobody changed it. The copy has
    /// no name, unless the file's rule keeps it.
    async fn open(
        &mut self,
        account: &AccountId,
        item: &Item,
        version: Option<&str>,
    ) -> Result<(), Problem> {
        let here = match version {
            None => self.kept.open(account, item),
            Some(_) => None,
        };
        let copy = if let Some(here) = here {
            here
        } else {
            let files = self.hub.files(account).await?;
            if version.is_none() && self.stays(&files, account, item).await {
                self.fetch(&files, account, item).await?
            } else {
                std::fs::create_dir_all(self.hub.folder())?;
                let mut copy = tempfile::tempfile_in(self.hub.folder())?;
                let mut out = Metered {
                    inner: tokio::fs::File::from_std(copy.try_clone()?),
                    meter: Arc::clone(&self.meter),
                };
                files.download(&item.id, version, &mut out).await?;
                out.flush().await?;
                copy.rewind()?;
                copy
            }
        };
        self.opened = Some(self.opener.open(&item.name, copy).await?);
        Ok(())
    }

    /// Whether the copy of a file that is opened stays here. If that can't be
    /// told, it doesn't.
    async fn stays(&self, files: &Files, account: &AccountId, item: &Item) -> bool {
        if item.version.is_none() || !self.kept.has_room(item.size.unwrap_or(0)) {
            return false;
        }
        let rules: Rules = self.choices.now().rules;
        match rule_of(files.as_ref(), account, &item.id, &rules).await {
            Ok((rule, _)) => rule.keeps(),
            Err(problem) => {
                tracing::warn!(%problem, "the download rule of a file can't be told");
                false
            }
        }
    }

    /// Downloads a file to where it stays.
    async fn fetch(
        &self,
        files: &Files,
        account: &AccountId,
        item: &Item,
    ) -> Result<std::fs::File, Problem> {
        let mut out = Metered {
            inner: self.kept.fill(account, item)?,
            meter: Arc::clone(&self.meter),
        };
        files.download(&item.id, None, &mut out).await?;
        out.inner.finish()
    }

    async fn keep(&self, account: &AccountId, item: &Item) -> Result<(), Problem> {
        let size = item.size.unwrap_or(0);
        self.meter.total.store(size, Ordering::Relaxed);
        if self.kept.has(account, item) {
            return Ok(());
        }
        if item.version.is_none() {
            return Err(Problem::NotAFile);
        }
        if !self.kept.has_room(size) {
            return Err(Problem::other(format!(
                "There is not enough room on this computer to keep {}.",
                item.name
            )));
        }
        let files = self.hub.files(account).await?;
        self.fetch(&files, account, item).await?;
        Ok(())
    }

    async fn copy(
        &mut self,
        from: &Files,
        item: &Item,
        to: &Files,
        folder: &ItemId,
        ways: Ways,
    ) -> Result<(), Problem> {
        if item.is_folder() {
            // Listed before the copy is made: it may go into itself.
            let inside = from.list(&item.id).await?;
            let made = self.copy_of_folder(to, item, folder, ways.same).await?;
            lock(&self.arrived).items.insert(item.id.clone());
            let size: u64 = inside.iter().filter_map(|item| item.size).sum();
            self.meter.total.fetch_add(size, Ordering::Relaxed);
            for item in inside {
                if ways.same && item.id == made {
                    continue;
                }
                let done = Box::pin(self.copy(from, &item, to, &made, ways)).await;
                self.go_on(&item.name, done)?;
            }
            return Ok(());
        }
        let part = item.id.to_string();
        let size = item.size.unwrap_or(0);
        if self.is_finished(&part) {
            self.came += 1;
            self.meter.add(usize::try_from(size).unwrap_or(0));
            return Ok(());
        }
        self.meter.unpaused().await;
        let arrived = if ways.same {
            let arrived = self.copy_inside(from, item, folder, ways).await?;
            self.meter.add(usize::try_from(size).unwrap_or(0));
            arrived
        } else if item.kind == Kind::File {
            let copied = self.copy_across(from, item, to, folder, ways.if_taken);
            Come::of(copied.await?)
        } else {
            self.documents += 1;
            return Ok(());
        };
        match arrived {
            Come::Copied => {
                lock(&self.arrived).items.insert(item.id.clone());
                self.came += 1;
            }
            Come::Moved => self.came += 1,
            Come::Skipped => self.skipped += 1,
        }
        self.finish(part);
        Ok(())
    }

    /// The folder that gets what is in this one. Beside the original it gets a
    /// number.
    async fn copy_of_folder(
        &self,
        to: &Files,
        item: &Item,
        folder: &ItemId,
        same: bool,
    ) -> Result<ItemId, Problem> {
        if !same || item.parent.as_ref() != Some(folder) {
            return self.folder(to, folder, &item.name).await;
        }
        // Tried again, it goes on in the folder it made.
        let made = format!("folder {} ", item.id);
        let known = lock(&self.finished)
            .iter()
            .find_map(|part| part.strip_prefix(&made)?.parse().ok());
        if let Some(known) = known {
            return Ok(known);
        }
        let name = free_name(to, folder, item).await?;
        let new = to.create_folder(folder, &name).await?.id;
        self.finish(format!("{made}{new}"));
        Ok(new)
    }

    /// Copies a file inside an account: the service does the work.
    async fn copy_inside(
        &self,
        files: &Files,
        item: &Item,
        folder: &ItemId,
        ways: Ways,
    ) -> Result<Come, Problem> {
        // A copy next to the original always gets a number.
        let beside = item.parent.as_ref() == Some(folder);
        let choice = if beside {
            IfTaken::KeepBoth
        } else {
            ways.if_taken
        };
        match choice {
            IfTaken::Skip if find(files, folder, &item.name).await?.is_some() => {
                return Ok(Come::Skipped);
            }
            IfTaken::KeepBoth => {
                let name = free_name(files, folder, item).await?;
                // Moved as it is, it keeps its versions and who can see it.
                if ways.moves && files.rename(&item.id, &name).await.is_ok() {
                    let moved = files.move_to(std::slice::from_ref(&item.id), folder);
                    moved
                        .await?
                        .into_iter()
                        .try_for_each(|(_, result)| result)?;
                    return Ok(Come::Moved);
                }
                files.copy_file(&item.id, folder, &name).await?;
            }
            IfTaken::Replace if find(files, folder, &item.name).await?.is_some() => {
                let copied = self.copy_across(files, item, files, folder, choice);
                return Ok(Come::of(copied.await?));
            }
            _ => {
                files.copy_file(&item.id, folder, &item.name).await?;
            }
        }
        Ok(Come::Copied)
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
    ) -> Result<bool, Problem> {
        std::fs::create_dir_all(self.hub.folder())?;
        let file = tempfile::tempfile_in(self.hub.folder())?;
        let mut out = tokio::fs::File::from_std(file.try_clone()?);
        from.download(&item.id, None, &mut out).await?;
        out.flush().await?;
        let size = file.metadata()?.len();
        let changed = u64::try_from(item.changed).unwrap_or(0);
        let modified = UNIX_EPOCH + Duration::from_secs(changed);
        let source = Source::new(From::Open(file), size, modified, &self.meter);
        put(to, folder, &item.name, if_taken, &source).await
    }
}

/// What became of a file.
enum Come {
    /// There are two now.
    Copied,
    /// It went there itself.
    Moved,
    Skipped,
}

impl Come {
    fn of(is_copied: bool) -> Self {
        if is_copied {
            Self::Copied
        } else {
            Self::Skipped
        }
    }
}

/// How a copy is made.
#[derive(Clone, Copy)]
struct Ways {
    /// Inside one account.
    same: bool,
    if_taken: IfTaken,
    /// The original goes afterwards.
    moves: bool,
}

async fn find(files: &Files, folder: &ItemId, name: &str) -> Result<Option<Item>, Problem> {
    let listed = files.list(folder).await?;
    Ok(listed.into_iter().find(|item| item.name == name))
}

/// Deletes what was uploaded from this computer, if it is still the same. Tells
/// of what stays.
fn delete_arrived(arrived: Arrived) -> Option<String> {
    let mut stays = None;
    for (path, size, modified) in arrived.files {
        let now = std::fs::symlink_metadata(&path);
        let is_same = now.is_ok_and(|now| {
            now.len() == size && now.modified().is_ok_and(|time| time == modified)
        });
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !is_same {
            stays = Some(format!(
                "{name} changed while it was uploaded, so it stays on this computer too."
            ));
        } else if let Err(error) = std::fs::remove_file(&path) {
            stays = Some(format!(
                "{name} is uploaded, but it can't be deleted from this computer: {error}"
            ));
        }
    }
    // Those with something left in them stay.
    for folder in arrived.folders.iter().rev() {
        let _ = std::fs::remove_dir(folder);
    }
    stays
}

/// Moves what has arrived elsewhere to the trash. Documents that are no files,
/// and what came into a folder meanwhile, stay where they are.
pub(crate) async fn take_away(
    files: &Files,
    item: &Item,
    arrived: &Mutex<Arrived>,
) -> Result<(), Problem> {
    let mut ids = Vec::new();
    if has_all(files, item, arrived, &mut ids).await? {
        ids = vec![item.id.clone()];
    }
    if ids.is_empty() {
        return Ok(());
    }
    let results = files.trash(&ids).await?;
    results.into_iter().try_for_each(|(_, result)| result)
}

/// Whether all of an item has arrived elsewhere. Else `parts` gets what has.
async fn has_all(
    files: &Files,
    item: &Item,
    arrived: &Mutex<Arrived>,
    parts: &mut Vec<ItemId>,
) -> Result<bool, Problem> {
    let mut all = lock(arrived).items.contains(&item.id);
    if !item.is_folder() {
        return Ok(all);
    }
    let mut mine = Vec::new();
    for inside in files.list(&item.id).await? {
        if Box::pin(has_all(files, &inside, arrived, &mut mine)).await? {
            mine.push(inside.id);
        } else {
            all = false;
        }
    }
    if !all {
        parts.append(&mut mine);
    }
    Ok(all)
}

/// The item's name, or the first number of it that is free in `folder`.
async fn free_name(files: &Files, folder: &ItemId, item: &Item) -> Result<String, Problem> {
    let listed = files.list(folder).await?;
    if !listed.iter().any(|one| one.name == item.name) {
        return Ok(item.name.clone());
    }
    let taken: HashSet<String> = listed.iter().map(|one| one.name.to_lowercase()).collect();
    Ok(numbered(&item.name, item.is_folder(), |name| {
        taken.contains(name)
    }))
}

/// Where something goes on this computer. `None`: nowhere, it is left out.
fn place(
    to: &Path,
    name: &str,
    is_folder: bool,
    if_taken: IfTaken,
) -> Result<Option<PathBuf>, Problem> {
    let first = to.join(name);
    let Ok(there) = first.symlink_metadata() else {
        return Ok(Some(first));
    };
    match if_taken {
        IfTaken::KeepBoth => Ok(Some(free_path(to, name, is_folder))),
        IfTaken::Skip => Ok(None),
        IfTaken::Replace if !is_folder && !there.is_dir() => Ok(Some(first)),
        IfTaken::Ask | IfTaken::Replace => Err(Problem::NameTaken { existing: None }),
    }
}

/// Uploads a file under `name`, or does what `if_taken` says. Returns whether
/// its content is there now.
async fn put(
    files: &Files,
    folder: &ItemId,
    name: &str,
    if_taken: IfTaken,
    source: &Source,
) -> Result<bool, Problem> {
    let there = match if_taken {
        IfTaken::Ask => None,
        _ => find(files, folder, name).await?,
    };
    match (there, if_taken) {
        (Some(_), IfTaken::Skip) => return Ok(false),
        (Some(there), IfTaken::Replace) if there.kind == Kind::File => {
            files
                .upload_version(&there.id, source.content().await?)
                .await?;
        }
        (Some(there), IfTaken::KeepBoth) => {
            let name = free_name(
                files,
                folder,
                &Item {
                    kind: Kind::File,
                    ..there
                },
            )
            .await?;
            files.upload(folder, &name, source.content().await?).await?;
        }
        (Some(there), _) => {
            return Err(Problem::NameTaken {
                existing: Some(there.id),
            });
        }
        (None, _) => {
            files.upload(folder, name, source.content().await?).await?;
        }
    }
    source.is_there();
    Ok(true)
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

    fn made(hub: Hub, opener: Opener) -> Transfers {
        let (choices, kept) = (Choices::of(hub.folder()), Kept::of(hub.folder()));
        Transfers::with(Arc::new(hub), opener, choices, kept)
    }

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
        made(hub, Opener::at(folder, Some(program)))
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

    const ONE: &str = "one";

    /// Transfers of made-up files, and the files.
    fn plain(folder: &Path) -> (Transfers, Arc<Samples>) {
        let accounts = Accounts::at(&folder.join("none"), App::Drive);
        let hub = Hub::new(accounts, folder.join("data"));
        let samples = Arc::new(Samples::default());
        hub.put(&AccountId(ONE.to_owned()), samples.clone());
        let transfers = made(hub, Opener::at(folder, None));
        (transfers, samples)
    }

    async fn names(files: &Samples, folder: &ItemId) -> Vec<String> {
        let listed = files.list(folder).await.expect("lists");
        let mut names: Vec<String> = listed.into_iter().map(|item| item.name).collect();
        names.sort();
        names
    }

    async fn add(files: &Samples, folder: &ItemId, name: &str, text: &str) -> Item {
        let content = Content {
            reader: Box::new(std::io::Cursor::new(text.as_bytes().to_vec())),
            size: text.len() as u64,
            modified: UNIX_EPOCH,
            way: None,
        };
        files.upload(folder, name, content).await.expect("adds")
    }

    fn up(from: &Path, folder: &ItemId, if_taken: IfTaken) -> Job {
        Job::Upload {
            from: from.to_owned(),
            account: AccountId(ONE.to_owned()),
            folder: folder.clone(),
            if_taken,
            then_delete: true,
        }
    }

    fn down(item: &Item, to: &Path, if_taken: IfTaken) -> Job {
        Job::Download {
            account: AccountId(ONE.to_owned()),
            item: item.clone(),
            version: None,
            to: to.to_owned(),
            if_taken,
            merge: true,
            then_trash: true,
        }
    }

    #[tokio::test]
    async fn what_is_moved_in_leaves_the_computer_once_it_arrived() {
        let folder = tempfile::tempdir().expect("a folder");
        let trip = folder.path().join("trip");
        std::fs::create_dir_all(trip.join("day")).expect("makes");
        std::fs::write(trip.join("a.txt"), "a").expect("writes");
        std::fs::write(trip.join("day/b.txt"), "b").expect("writes");
        let (transfers, files) = plain(folder.path());
        let id = transfers.start(up(&trip, &files.top(), IfTaken::Ask));
        let over = transfers.wait(id).await.expect("is there");
        assert_eq!(over.status, Status::Done);
        assert!(!trip.exists());
        let there = find(&(files.clone() as Files), &files.top(), "trip").await;
        let there = there.expect("lists").expect("is there");
        assert_eq!(names(&files, &there.id).await, ["a.txt", "day"]);
    }

    #[tokio::test]
    async fn what_did_not_arrive_stays_on_the_computer() {
        let folder = tempfile::tempdir().expect("a folder");
        let trip = folder.path().join("trip");
        std::fs::create_dir(&trip).expect("makes");
        for name in ["a.txt", "refused.txt", "taken.txt"] {
            std::fs::write(trip.join(name), name).expect("writes");
        }
        std::os::unix::fs::symlink("/etc", trip.join("link")).expect("links");
        let (transfers, files) = plain(folder.path());
        let there = files.create_folder(&files.top(), "trip").await;
        let there = there.expect("makes").id;
        add(&files, &there, "taken.txt", "old").await;
        let id = transfers.start(up(&trip, &files.top(), IfTaken::Skip));
        let over = transfers.wait(id).await.expect("is there");
        assert!(matches!(over.status, Status::Failed(_)), "{over:?}");
        assert_eq!(names(&files, &there).await, ["a.txt", "taken.txt"]);
        // Nothing goes before all of it is over without a problem.
        for name in ["a.txt", "refused.txt", "taken.txt", "link"] {
            assert!(trip.join(name).symlink_metadata().is_ok(), "{name}");
        }
        std::fs::remove_file(trip.join("refused.txt")).expect("deletes");
        transfers.try_again(id, None);
        let over = transfers.wait(id).await.expect("is there");
        assert_eq!(over.status, Status::Done);
        assert!(!trip.join("a.txt").exists());
        assert!(trip.join("taken.txt").exists());
        assert!(trip.join("link").symlink_metadata().is_ok());
    }

    #[test]
    fn a_file_that_changed_meanwhile_is_not_deleted() {
        let folder = tempfile::tempdir().expect("a folder");
        let (same, other) = (folder.path().join("same"), folder.path().join("other"));
        let mut arrived = Arrived::default();
        for path in [&same, &other] {
            std::fs::write(path, "old").expect("writes");
            let known = path.metadata().expect("is there");
            let time = known.modified().expect("has a time");
            arrived.files.push((path.clone(), known.len(), time));
        }
        std::fs::write(&other, "longer").expect("writes");
        let stays = delete_arrived(arrived).expect("tells");
        assert!(stays.contains("other changed"), "{stays}");
        assert!(!same.exists());
        assert!(other.exists());
    }

    #[tokio::test]
    async fn what_is_moved_out_goes_to_the_trash_once_it_arrived() {
        let folder = tempfile::tempdir().expect("a folder");
        let to = folder.path().join("to");
        std::fs::create_dir(&to).expect("makes");
        let (transfers, files) = plain(folder.path());
        let trip = files.create_folder(&files.top(), "trip").await;
        let trip = trip.expect("makes");
        let a = add(&files, &trip.id, "a.txt", "new a").await;
        let b = add(&files, &trip.id, "b.txt", "new b").await;
        // The folder is there already: what is in it is put together.
        std::fs::create_dir(to.join("trip")).expect("makes");
        std::fs::write(to.join("trip/b.txt"), "my b").expect("writes");
        let id = transfers.start(down(&trip, &to, IfTaken::Ask));
        let over = transfers.wait(id).await.expect("is there");
        assert!(over.is_taken(), "{over:?}");
        assert!(files.left_trash.lock().expect("is free").is_empty());

        transfers.answer_all(over.batch, IfTaken::Skip);
        let over = transfers.wait(id).await.expect("is there");
        assert_eq!(over.status, Status::Done);
        let read = |name| std::fs::read_to_string(to.join("trip").join(name)).expect("reads");
        assert_eq!(
            (read("a.txt"), read("b.txt")),
            ("new a".into(), "my b".into())
        );
        // The one that was skipped keeps its place, and the folder too.
        assert_eq!(*files.left_trash.lock().expect("is free"), [a.id]);
        assert_eq!(names(&files, &trip.id).await, ["b.txt"]);

        let id = transfers.start(down(&b, &to.join("trip"), IfTaken::Replace));
        let over = transfers.wait(id).await.expect("is there");
        assert_eq!(over.status, Status::Done);
        assert_eq!(read("b.txt"), "new b");
        assert!(files.left_trash.lock().expect("is free").contains(&b.id));
    }

    #[tokio::test]
    async fn an_upload_is_as_far_as_the_service_has_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let slow = folder.path().join("slow.bin");
        std::fs::write(&slow, [1; 400]).expect("writes");
        let (transfers, files) = plain(folder.path());
        let mut changed = transfers.watch();
        let id = transfers.start(up(&slow, &files.top(), IfTaken::Ask));
        while transfers.list()[0].done == 0 {
            changed.changed().await.expect("goes on");
        }
        transfers.pause(id, true);
        let held = transfers.list()[0].clone();
        assert!(held.done < 400 && held.percent() < 99, "{held:?}");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(transfers.list()[0].done, held.done);
        transfers.pause(id, false);
        let over = transfers.wait(id).await.expect("is there");
        assert_eq!((over.status, over.done), (Status::Done, 400));
        // A service that doesn't tell: all at once, when it is there.
        let quick = folder.path().join("quick.bin");
        std::fs::write(&quick, [1; 400]).expect("writes");
        let id = transfers.start(up(&quick, &files.top(), IfTaken::Ask));
        let over = transfers.wait(id).await.expect("is there");
        assert_eq!((over.status, over.done), (Status::Done, 400));
    }

    #[tokio::test]
    async fn one_answer_and_one_stop_are_for_all_that_were_started_together() {
        let folder = tempfile::tempdir().expect("a folder");
        let (transfers, files) = plain(folder.path());
        let jobs = ["a.txt", "b.txt"].map(|name| {
            let path = folder.path().join(name);
            std::fs::write(&path, "new").expect("writes");
            up(&path, &files.top(), IfTaken::Ask)
        });
        for name in ["a.txt", "b.txt"] {
            add(&files, &files.top(), name, "old").await;
        }
        let batch = transfers.start_all(jobs).expect("starts");
        for transfer in transfers.list() {
            let over = transfers.wait(transfer.id).await.expect("is there");
            assert!(over.is_taken(), "{over:?}");
            assert_eq!(over.batch, batch);
        }
        transfers.answer_all(batch, IfTaken::KeepBoth);
        for transfer in transfers.list() {
            let over = transfers.wait(transfer.id).await.expect("is there");
            assert_eq!(over.status, Status::Done);
        }
        let there = names(&files, &files.top()).await;
        for name in ["a.txt", "a (2).txt", "b.txt", "b (2).txt"] {
            assert!(there.iter().any(|one| one == name), "{there:?}");
        }

        let endless = || Job::Download {
            account: AccountId(ONE.to_owned()),
            item: item(crate::testing::LONG, Kind::File),
            version: None,
            to: folder.path().to_owned(),
            if_taken: IfTaken::KeepBoth,
            merge: false,
            then_trash: true,
        };
        let batch = transfers.start_all([endless(), endless()]).expect("starts");
        transfers.stop_all(batch);
        for transfer in transfers.list().iter().filter(|one| one.batch == batch) {
            let over = transfers.wait(transfer.id).await.expect("is there");
            assert_eq!(over.status, Status::Cancelled);
        }
        assert!(files.left_trash.lock().expect("is free").is_empty());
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
