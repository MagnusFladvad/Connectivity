//! What programs wrote and the service doesn't have yet.
//!
//! Each such file is on disk in `unsent/<random>/<name>`, from where it is
//! uploaded, and which the upload deletes. `unsent/<random>.data` is the same
//! file under another name, for who reads it until the service shows the new
//! content. `unsent/<random>.json` says where it goes; with it, a later start
//! uploads what was left. Files that are only for a moment have none.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use accounts_client::AccountId;
use serde::{Deserialize, Serialize};

use super::lock;
use super::world::{Folder, World};
use crate::{IfTaken, Item, ItemId, Job, Status};
use app_core::files::write_private;

/// How long to wait before the service is asked again whether it has a file.
const AGAIN: Duration = Duration::from_secs(1);
/// How often it is asked. Then somebody else has moved the file away.
const TRIES: u32 = 6;
/// The least time between two looks at all transfers.
const LOOK: Duration = Duration::from_millis(100);

/// Where a file belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Spot {
    pub(super) folder: Folder,
    /// Its name at the service.
    pub(super) name: String,
}

/// The note beside a file.
#[derive(Serialize, Deserialize)]
struct Note {
    account: String,
    folder: String,
    name: String,
}

/// A file that programs write.
pub(super) struct Draft {
    /// The folder that it is in. Its name is random.
    home: PathBuf,
    state: Mutex<State>,
}

struct State {
    spot: Spot,
    /// The mount that made it, if it is only for a moment.
    only_in: Option<u64>,
    /// The version that it replaces.
    old: Option<String>,
    /// It is deleted, or the service has it.
    gone: bool,
    /// The handles that may write.
    writers: usize,
    /// Counts the changes.
    now: u64,
    /// The change that was uploaded last, or is on its way.
    sent: u64,
    transfer: Option<u64>,
    /// The upload is done. The service may not show it yet.
    arrived: bool,
    /// When to upload it, or to ask for it.
    due: Option<Instant>,
    tries: u32,
}

impl Draft {
    fn new(home: PathBuf, spot: Spot, only_in: Option<u64>, old: Option<String>) -> Self {
        Self {
            home,
            state: Mutex::new(State {
                spot,
                only_in,
                old,
                gone: false,
                writers: 0,
                now: 1,
                sent: 0,
                transfer: None,
                arrived: false,
                due: None,
                tries: 0,
            }),
        }
    }

    fn data(&self) -> PathBuf {
        self.home.with_extension("data")
    }

    /// How the file is now, unless it is gone.
    pub(super) fn about(&self) -> Option<std::fs::Metadata> {
        std::fs::metadata(self.data()).ok()
    }

    /// The file, to read.
    pub(super) fn open(&self) -> std::io::Result<File> {
        File::open(self.data())
    }

    pub(super) fn is_for_a_moment(&self) -> bool {
        lock(&self.state).only_in.is_some()
    }

    /// Whether the service has it, as far as the upload says.
    pub(super) fn has_arrived(&self) -> bool {
        lock(&self.state).arrived
    }

    /// Whether the service may have got it already.
    pub(super) fn was_sent(&self) -> bool {
        lock(&self.state).transfer.is_some()
    }

    fn write_note(&self, spot: &Spot) -> std::io::Result<()> {
        let note = Note {
            account: spot.folder.0.0.clone(),
            folder: spot.folder.1.to_string(),
            name: spot.name.clone(),
        };
        write_private(
            &self.home.with_extension("json"),
            &serde_json::to_vec(&note)?,
        )
    }

    /// Gives the file the name under which it is uploaded.
    fn link(&self, name: &str) -> std::io::Result<()> {
        match std::fs::hard_link(self.data(), self.home.join(name)) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => Err(error),
            _ => Ok(()),
        }
    }

    fn delete(&self) {
        // The note first: without it, the rest is nothing that must arrive.
        let _ = std::fs::remove_file(self.home.with_extension("json"));
        let _ = std::fs::remove_dir_all(&self.home);
        let _ = std::fs::remove_file(self.data());
    }
}

/// All of them.
#[derive(Default)]
pub(super) struct Drafts {
    all: Mutex<HashMap<Folder, HashMap<String, Arc<Draft>>>>,
    /// Counts up when one comes or goes.
    changes: AtomicU64,
}

impl Drafts {
    /// What was not uploaded the last time.
    pub(super) fn left_in(unsent: &Path) -> Self {
        let drafts = Self::default();
        let mut stays: HashSet<PathBuf> = HashSet::new();
        let entries = || std::fs::read_dir(unsent).into_iter().flatten().flatten();
        let mut notes: Vec<PathBuf> = entries().map(|entry| entry.path()).collect();
        notes.retain(|note| note.extension().is_some_and(|ending| ending == "json"));
        // The latest first.
        notes.sort_by_key(|note| {
            std::cmp::Reverse(std::fs::metadata(note).and_then(|it| it.modified()).ok())
        });
        for note in notes {
            let home = note.with_extension("");
            stays.insert(home.clone());
            let Some(spot) = read_note(&note) else {
                // Nobody knows where it belongs, but its content is somebody's.
                tracing::warn!("can't read where a file that was not uploaded belongs");
                continue;
            };
            let draft = Draft::new(home, spot.clone(), None, None);
            let whole = draft.home.join(&spot.name);
            if !whole.is_file() {
                // It was uploaded.
                draft.delete();
                continue;
            }
            if draft.about().is_none() && std::fs::hard_link(&whole, draft.data()).is_err() {
                continue;
            }
            lock(&draft.state).due = Some(Instant::now());
            let mut all = lock(&drafts.all);
            let folder = all.entry(spot.folder).or_default();
            if folder.contains_key(&spot.name) {
                // It was being replaced by that one when the computer stopped.
                draft.delete();
                continue;
            }
            folder.insert(spot.name, Arc::new(draft));
        }
        // Files for a moment, and some that were only begun.
        for entry in entries() {
            let path = entry.path();
            if !stays.contains(&path.with_extension("")) {
                let _ = std::fs::remove_dir_all(&path);
                let _ = std::fs::remove_file(&path);
            }
        }
        drafts
    }

    pub(super) fn at(&self, spot: &Spot) -> Option<Arc<Draft>> {
        lock(&self.all).get(&spot.folder)?.get(&spot.name).cloned()
    }

    /// The names of those in a folder, and the count of changes before.
    pub(super) fn names(&self, folder: &Folder) -> (u64, Vec<String>) {
        let all = lock(&self.all);
        let names = all.get(folder).map(|inside| inside.keys().cloned());
        (self.changes(), names.into_iter().flatten().collect())
    }

    pub(super) fn changes(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }

    fn all(&self) -> Vec<Arc<Draft>> {
        lock(&self.all)
            .values()
            .flat_map(|inside| inside.values().cloned())
            .collect()
    }

    /// The transfers that are not over.
    pub(super) fn on_their_way(&self) -> Vec<u64> {
        let all = self.all().into_iter();
        all.filter_map(|draft| {
            let state = lock(&draft.state);
            state.transfer.filter(|_| !state.arrived)
        })
        .collect()
    }

    /// Takes it off the list, if it is still there.
    fn take(&self, spot: &Spot, draft: &Arc<Draft>) {
        let mut all = lock(&self.all);
        if let Some(inside) = all.get_mut(&spot.folder)
            && inside
                .get(&spot.name)
                .is_some_and(|one| Arc::ptr_eq(one, draft))
        {
            inside.remove(&spot.name);
            if inside.is_empty() {
                all.remove(&spot.folder);
            }
            self.changes.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn put(&self, spot: &Spot, draft: &Arc<Draft>) -> Option<Arc<Draft>> {
        let mut all = lock(&self.all);
        let inside = all.entry(spot.folder.clone()).or_default();
        let before = inside.insert(spot.name.clone(), Arc::clone(draft));
        self.changes.fetch_add(1, Ordering::SeqCst);
        before
    }
}

fn read_note(file: &Path) -> Option<Spot> {
    let note: Note = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let is_name = !note.name.contains('/') && !matches!(note.name.as_str(), "" | "." | "..");
    is_name.then_some(Spot {
        folder: (AccountId(note.account), note.folder.parse().ok()?),
        name: note.name,
    })
}

/// Who may write a file. When the last one goes, it is uploaded.
pub(super) struct Writer {
    world: Arc<World>,
    pub(super) draft: Arc<Draft>,
    pub(super) file: Arc<File>,
}

impl Writer {
    /// Changes the content. An upload that runs is stopped first: it would have
    /// a part of the old and a part of the new.
    pub(super) fn change<T>(
        &self,
        change: impl FnOnce(&File) -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        {
            let mut state = lock(&self.draft.state);
            if state.sent == state.now && !state.gone {
                if let Some(transfer) = state.transfer.filter(|_| !state.arrived) {
                    self.world.transfers.cancel(transfer);
                }
                // The upload may have deleted it.
                self.draft.link(&state.spot.name)?;
            }
            state.arrived = false;
            state.now += 1;
        }
        change(&self.file)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let mut state = lock(&self.draft.state);
        state.writers -= 1;
        if state.writers == 0 {
            if state.sent != state.now {
                state.due = Some(Instant::now() + self.world.ways.delay);
            }
            drop(state);
            self.world.wake.notify_one();
        }
    }
}

/// A file before anyone can see it.
pub(super) struct Begun {
    home: PathBuf,
    pub(super) file: File,
    is_done: bool,
}

impl Drop for Begun {
    fn drop(&mut self) {
        if !self.is_done {
            let _ = std::fs::remove_file(self.home.with_extension("data"));
            let _ = std::fs::remove_dir(&self.home);
        }
    }
}

impl World {
    /// Begins a file that is uploaded later.
    pub(super) fn begin(&self) -> std::io::Result<Begun> {
        let mut folder = std::fs::DirBuilder::new();
        folder.mode(0o700).recursive(true).create(&self.unsent)?;
        let home = self.unsent.join(format!("{:032x}", rand::random::<u128>()));
        folder.create(&home)?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(home.with_extension("data"));
        match file {
            Ok(file) => Ok(Begun {
                home,
                file,
                is_done: false,
            }),
            Err(error) => {
                let _ = std::fs::remove_dir(&home);
                Err(error)
            }
        }
    }

    /// Shows a file that was begun, in place of `old`. If another program was
    /// quicker, its file counts. `only_in` is the mount that shows it, if it is
    /// only for a moment.
    pub(super) fn show(
        self: &Arc<Self>,
        mut begun: Begun,
        spot: &Spot,
        only_in: Option<u64>,
        old: Option<&Item>,
    ) -> std::io::Result<Writer> {
        if let Some(there) = self.drafts.at(spot)
            && let Some(writer) = self.writer(&there)?
        {
            return Ok(writer);
        }
        let old = old.and_then(|old| old.version.clone());
        let draft = Draft::new(begun.home.clone(), spot.clone(), only_in, old);
        draft.link(&spot.name)?;
        begun.is_done = true;
        if only_in.is_none()
            && let Err(error) = draft.write_note(spot)
        {
            draft.delete();
            return Err(error);
        }
        let draft = Arc::new(draft);
        let writer = self.writer(&draft)?;
        self.drafts.put(spot, &draft);
        writer.ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }

    /// Lets someone write. `None` if the file is gone from here meanwhile.
    pub(super) fn writer(self: &Arc<Self>, draft: &Arc<Draft>) -> std::io::Result<Option<Writer>> {
        let mut state = lock(&draft.state);
        if state.gone {
            return Ok(None);
        }
        let file = File::options().read(true).write(true).open(draft.data())?;
        state.writers += 1;
        Ok(Some(Writer {
            world: Arc::clone(self),
            draft: Arc::clone(draft),
            file: Arc::new(file),
        }))
    }

    /// Deletes a file here. Who has it open can go on.
    pub(super) fn discard(&self, draft: &Arc<Draft>) {
        let spot = {
            let mut state = lock(&draft.state);
            state.gone = true;
            if let Some(transfer) = state.transfer.filter(|_| !state.arrived) {
                self.transfers.cancel(transfer);
            }
            draft.delete();
            state.spot.clone()
        };
        self.drafts.take(&spot, draft);
    }

    /// Gives a file another place. What was there is replaced by it: `old` is
    /// what the service has there. It is uploaded from now on, unless it is
    /// still only for a moment.
    pub(super) fn replace(
        &self,
        writer: &Writer,
        to: &Spot,
        is_for_a_moment: bool,
        old: Option<&Item>,
    ) -> std::io::Result<()> {
        // It must go up again, as what it is now.
        writer.change(|_| Ok(()))?;
        let draft = &writer.draft;
        let from = {
            let mut state = lock(&draft.state);
            let is_new_name = state.spot.name != to.name;
            if is_new_name {
                draft.link(&to.name)?;
            }
            if !is_for_a_moment {
                draft.write_note(to)?;
                state.only_in = None;
            }
            if is_new_name {
                let _ = std::fs::remove_file(draft.home.join(&state.spot.name));
            }
            // Another place needs another transfer.
            state.transfer = None;
            state.old = old.and_then(|old| old.version.clone());
            std::mem::replace(&mut state.spot, to.clone())
        };
        self.drafts.take(&from, draft);
        if let Some(before) = self.drafts.put(to, draft) {
            let mut state = lock(&before.state);
            state.gone = true;
            if let Some(transfer) = state.transfer.filter(|_| !state.arrived) {
                self.transfers.cancel(transfer);
            }
            before.delete();
        }
        Ok(())
    }

    /// Forgets the files for a moment that a mount made.
    pub(super) fn forget_moments(&self, mount: u64) {
        for draft in self.drafts.all() {
            if lock(&draft.state).only_in == Some(mount) {
                self.discard(&draft);
            }
        }
    }

    /// Lets go of a file that the service has now. Who reads it next, reads it
    /// there.
    pub(super) fn settle(&self, draft: &Arc<Draft>) -> bool {
        let spot = {
            let mut state = lock(&draft.state);
            if state.gone || !state.arrived || state.writers > 0 || state.sent != state.now {
                return false;
            }
            state.gone = true;
            state.spot.clone()
        };
        self.drafts.take(&spot, draft);
        draft.delete();
        true
    }

    /// Uploads what is due, and sees what has arrived. Returns the folders to
    /// look into, and when to come back.
    fn look(&self) -> (HashMap<Folder, Vec<Arc<Draft>>>, Option<Instant>) {
        let mut arrived: HashMap<Folder, Vec<Arc<Draft>>> = HashMap::new();
        let mut next: Option<Instant> = None;
        let drafts = self.drafts.all();
        if drafts.is_empty() {
            return (arrived, next);
        }
        let listed = self.transfers.list().into_iter();
        let listed: HashMap<u64, Status> = listed.map(|one| (one.id, one.status)).collect();
        let now = Instant::now();
        for draft in drafts {
            let mut state = lock(&draft.state);
            if state.gone || state.only_in.is_some() {
                continue;
            }
            if let Some(transfer) = state.transfer
                && !state.arrived
            {
                let is_here = draft.home.join(&state.spot.name).exists();
                let is_done = match listed.get(&transfer) {
                    Some(Status::Done) => true,
                    // Somebody took it off the list.
                    None => !is_here,
                    Some(_) => false,
                };
                if is_done && state.sent == state.now {
                    state.arrived = true;
                    state.tries = 0;
                    state.due = Some(now);
                } else if is_done || (!is_here && listed.get(&transfer).is_some_and(is_failed)) {
                    // An older content arrived, or a transfer that was stopped
                    // too late took the file away.
                    state.transfer = None;
                    state.due.get_or_insert(now);
                }
            }
            let Some(due) = state.due.filter(|_| state.writers == 0) else {
                continue;
            };
            if due > now {
                next = Some(next.map_or(due, |next| next.min(due)));
                continue;
            }
            state.due = None;
            if state.arrived {
                let folder = state.spot.folder.clone();
                drop(state);
                arrived.entry(folder).or_default().push(draft);
            } else {
                self.send(&draft, &mut state, &listed);
            }
        }
        (arrived, next)
    }

    fn send(&self, draft: &Draft, state: &mut State, listed: &HashMap<u64, Status>) {
        if let Err(error) = draft.link(&state.spot.name) {
            tracing::error!(%error, "can't prepare an upload");
            state.due = Some(Instant::now() + AGAIN * 10);
            return;
        }
        state.sent = state.now;
        // One that failed goes on under its own line. One that was stopped may
        // believe that it was done.
        if let Some(transfer) = state.transfer
            && matches!(listed.get(&transfer), Some(Status::Failed(_)))
        {
            self.transfers.try_again(transfer, None);
            return;
        }
        state.transfer = Some(self.transfers.start(Job::Upload {
            from: draft.home.join(&state.spot.name),
            account: state.spot.folder.0.clone(),
            folder: state.spot.folder.1.clone(),
            if_taken: IfTaken::Replace,
            then_delete: true,
        }));
    }

    /// Reads a folder where files have arrived. Those that are there now are
    /// read from there from now on.
    async fn see(self: Arc<Self>, folder: Folder, drafts: Vec<Arc<Draft>>) {
        let listing = self.list(&folder, Duration::ZERO).await;
        for draft in drafts {
            let is_there = {
                let state = lock(&draft.state);
                let found = listing.as_ref().ok().and_then(|listing| {
                    let mut items = listing.items.iter();
                    items.find(|item| item.name == state.spot.name && !item.is_folder())
                });
                found.is_some_and(|item| item.version.is_none() || item.version != state.old)
                    || (listing.is_ok() && state.tries >= TRIES)
            };
            if is_there && self.settle(&draft) {
                continue;
            }
            let mut state = lock(&draft.state);
            if state.arrived {
                state.due = Some(Instant::now() + AGAIN * 2_u32.pow(state.tries.min(TRIES)));
                if listing.is_ok() {
                    state.tries += 1;
                }
            }
        }
        self.wake.notify_one();
    }
}

fn is_failed(status: &Status) -> bool {
    matches!(status, Status::Failed(_) | Status::Cancelled)
}

/// Follows the uploads for as long as there is a world.
pub(super) async fn follow(world: Weak<World>) {
    let Some(mut changed) = world.upgrade().map(|world| world.transfers.watch()) else {
        return;
    };
    while let Some(now) = world.upgrade() {
        // The world is not held while this waits.
        let wake = Arc::clone(&now.wake);
        let (arrived, next) = now.look();
        for (folder, drafts) in arrived {
            tokio::spawn(Arc::clone(&now).see(folder, drafts));
        }
        drop(now);
        tokio::time::sleep(LOOK).await;
        // Now and then it looks whether anybody still needs it.
        let most = Instant::now() + Duration::from_secs(1);
        let next = next.map_or(most, |next| next.min(most));
        let waits = tokio::time::timeout_at(next.into(), async {
            tokio::select! {
                _ = changed.changed() => {}
                () = wake.notified() => {}
            }
        });
        let _ = waits.await;
    }
}

/// Whether programs make a file of this name only for a moment, such as to tell
/// each other that they have another one open.
pub(super) fn is_for_a_moment(name: &str) -> bool {
    (name.starts_with(".~lock.") && name.ends_with('#'))
        || name.starts_with(".goutputstream-")
        || [".swp", ".kate-swp", ".part"]
            .iter()
            .any(|ending| name.ends_with(ending))
        || matches!(name, ".directory" | "4913")
}

/// The ID of the folder that an item is in, if it can be changed there.
pub(super) fn parent(account: &AccountId, item: &Item) -> Option<Folder> {
    let parent: &ItemId = item.parent.as_ref()?;
    Some((account.clone(), parent.clone()))
}
