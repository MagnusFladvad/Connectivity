//! Parts of Drive at places on this computer, as ordinary folders and files:
//! everything, an account, a folder or a file. Other programs can read, add,
//! change, rename, move and delete there.
//!
//! What programs write is kept in a folder of the app until the service has it
//! (`drafts.rs`). What they read comes when they read it (`source.rs`).

mod drafts;
mod files;
mod fuse;
mod nodes;
mod place;
mod source;
mod tree;
mod world;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use self::nodes::{Shown, What};
pub use self::place::{check_place, set_mount};
use self::tree::Tree;
use self::world::{Ways, World};
use app_core::files::write_private;

use crate::files::local_name;
use crate::{Choices, Hub, Item, Kept, Kind, Mount, Problem, Spot, Transfers};

/// How long to wait for another process that shows the mounts.
const ALONE: Duration = Duration::from_secs(5);
/// How often to look at the choices: another process may change them.
const LOOK: Duration = Duration::from_secs(2);
/// How long to wait after a mount failed.
const AGAIN: Duration = Duration::from_secs(10);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How a mount is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MountState {
    /// It is there.
    Shown,
    /// It can't be there.
    Problem(Problem),
}

/// The mounts that the user chose, and how they are doing.
#[derive(Clone)]
pub struct Mounts(Arc<Inner>);

struct Inner {
    hub: Arc<Hub>,
    transfers: Transfers,
    choices: Choices,
    kept: Kept,
    ways: Ways,
    states: watch::Sender<Vec<(Mount, MountState)>>,
}

/// What the process that shows the mounts tells the others.
#[derive(Default, Serialize, Deserialize)]
struct Told {
    /// Each with its problem.
    mounts: Vec<(Mount, Option<String>)>,
    /// The places that were made for them.
    made: Vec<PathBuf>,
}

impl Mounts {
    /// Shows nothing before [`Self::run`].
    #[must_use]
    pub fn new(hub: Arc<Hub>, transfers: Transfers, choices: Choices, kept: Kept) -> Self {
        Self::with(hub, transfers, choices, kept, Ways::default())
    }

    fn with(hub: Arc<Hub>, transfers: Transfers, choices: Choices, kept: Kept, ways: Ways) -> Self {
        Self(Arc::new(Inner {
            hub,
            transfers,
            choices,
            kept,
            ways,
            states: watch::Sender::default(),
        }))
    }

    /// How each mount is doing, here or in another process that shows them.
    /// One that isn't listed is on its way.
    #[must_use]
    pub fn states(&self) -> watch::Receiver<Vec<(Mount, MountState)>> {
        self.0.states.subscribe()
    }

    /// Shows what the user chose for as long as this runs, and uploads what
    /// programs write there. One process does it at a time; the others wait
    /// here until it ends.
    pub async fn run(&self) -> Result<(), Problem> {
        let this = &*self.0;
        let folder = this.hub.folder();
        std::fs::create_dir_all(folder)?;
        let told = folder.join("mounts.json");
        let alone = loop {
            let file = File::create(folder.join("mounts.lock"))?;
            match file.try_lock() {
                Ok(()) => break file,
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
            self.tell(read(&told).mounts.into_iter().map(|(mount, problem)| {
                let state = problem.map_or(MountState::Shown, |problem| {
                    MountState::Problem(Problem::other(problem))
                });
                (mount, state)
            }));
            tokio::time::sleep(ALONE).await;
        };
        // A crash may have left some.
        let _ = tokio::task::spawn_blocking(place::clean).await;
        let world = World::start(
            Arc::clone(&this.hub),
            this.transfers.clone(),
            this.choices.clone(),
            this.kept.clone(),
            this.ways.clone(),
            alone,
        );
        let mut all = All {
            mounts: self.clone(),
            made: read(&told).made,
            told,
            world,
            active: Vec::new(),
            failed: HashMap::new(),
            states: None,
            found: Arc::default(),
            looked: Arc::default(),
        };
        let mut changed = this.choices.watch();
        loop {
            let _ = changed.borrow_and_update();
            let states = all.update(this.choices.now().mounts).await;
            self.tell(states);
            tokio::select! {
                _ = changed.changed() => {}
                () = all.looked.notified() => {}
                () = tokio::time::sleep(LOOK) => {}
            }
        }
    }

    fn tell(&self, states: impl IntoIterator<Item = (Mount, MountState)>) {
        let states: Vec<_> = states.into_iter().collect();
        self.0.states.send_if_modified(|now| {
            let is_new = *now != states;
            *now = states;
            is_new
        });
    }
}

fn read(told: &Path) -> Told {
    let text = std::fs::read(told).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

/// Something that is mounted.
struct Active {
    mount: Mount,
    session: Option<fuse::Session>,
    helper: Option<Child>,
}

impl Drop for Active {
    fn drop(&mut self) {
        // It would think that this program crashed.
        if let Some(helper) = &mut self.helper {
            let _ = helper.kill();
            let _ = helper.wait();
        }
        drop(self.session.take());
    }
}

/// What is known of the items that are to be mounted.
type Found = HashMap<Spot, Option<Result<Item, Problem>>>;

/// All mounts of this process.
struct All {
    mounts: Mounts,
    world: Arc<World>,
    told: PathBuf,
    made: Vec<PathBuf>,
    active: Vec<Active>,
    /// When each failed, and why.
    failed: HashMap<(Spot, PathBuf), (Instant, Problem)>,
    /// What the other processes know.
    states: Option<Vec<(Mount, MountState)>>,
    found: Arc<Mutex<Found>>,
    /// An answer has come.
    looked: Arc<Notify>,
}

impl All {
    /// Makes the mounts agree with what is wanted.
    async fn update(&mut self, wanted: Vec<Mount>) -> Vec<(Mount, MountState)> {
        let gone = self.active.extract_if(.., |active| {
            let ended = active.session.as_ref().is_none_or(fuse::Session::has_ended);
            ended || !wanted.contains(&active.mount)
        });
        let gone: Vec<Active> = gone.collect();
        let places: Vec<PathBuf> = gone.iter().map(|active| active.mount.at.clone()).collect();
        // It can take a while if a program uses one.
        let _ = tokio::task::spawn_blocking(move || drop(gone)).await;
        for at in places {
            self.unmade(&at);
        }
        self.failed
            .retain(|(what, at), _| wanted.iter().any(|one| one.what == *what && one.at == *at));
        lock(&self.found).retain(|what, _| wanted.iter().any(|one| one.what == *what));
        let mut states = Vec::new();
        let mut earlier: Vec<Mount> = Vec::new();
        for mount in wanted {
            let key = (mount.what.clone(), mount.at.clone());
            let is_shown = self.active.iter().any(|active| active.mount == mount);
            let waits = self.failed.get(&key);
            let waits = waits.filter(|(when, _)| when.elapsed() < AGAIN);
            let shown = if is_shown {
                Some(Ok(()))
            } else if let Some((_, problem)) = waits {
                Some(Err(problem.clone()))
            } else {
                self.show(&mount, &earlier)
            };
            let state = match shown {
                Some(Ok(())) => {
                    self.failed.remove(&key);
                    Some(MountState::Shown)
                }
                Some(Err(problem)) => {
                    let when = (Instant::now(), problem.clone());
                    self.failed.entry(key).or_insert(when);
                    Some(MountState::Problem(problem))
                }
                None => None,
            };
            earlier.push(mount.clone());
            states.extend(state.map(|state| (mount, state)));
        }
        if self.states.as_ref() != Some(&states) {
            self.write(&states);
            self.states = Some(states.clone());
        }
        states
    }

    /// Mounts something. `None` if it is not known yet what it is.
    fn show(&mut self, mount: &Mount, earlier: &[Mount]) -> Option<Result<(), Problem>> {
        self.failed.remove(&(mount.what.clone(), mount.at.clone()));
        let what = match &mount.what {
            Spot::Everything => What::Accounts,
            Spot::Account(account) => What::Folder(account.clone(), None),
            Spot::Item(account, id) => {
                let item = match self.item(&mount.what)? {
                    Ok(item) => item,
                    Err(problem) => return Some(Err(problem)),
                };
                match item.kind {
                    Kind::Folder => What::Folder(account.clone(), Some(Box::new(item))),
                    Kind::File => {
                        let folder = drafts::parent(account, &item);
                        What::File(Box::new(Shown {
                            may_change: folder.is_some() && local_name(&item.name) == item.name,
                            spot: drafts::Spot {
                                folder: folder.unwrap_or_else(|| (account.clone(), id.clone())),
                                name: item.name.clone(),
                            },
                            item: Some(item),
                        }))
                    }
                    Kind::Document | Kind::Spreadsheet => {
                        return Some(Err(Problem::OnlyInBrowser));
                    }
                }
            }
        };
        Some(self.mount(mount, what, earlier))
    }

    fn mount(&mut self, mount: &Mount, what: What, earlier: &[Mount]) -> Result<(), Problem> {
        let is_folder = !matches!(what, What::File(_));
        check_place(is_folder, &mount.at, earlier)?;
        if place::make(is_folder, &mount.at)? && !self.made.contains(&mount.at) {
            self.made.push(mount.at.clone());
        }
        let tree = Tree::new(Arc::clone(&self.world), what);
        match fuse::show(tree, &mount.at) {
            Ok(session) => {
                let is_made = self.made.contains(&mount.at);
                self.active.push(Active {
                    mount: mount.clone(),
                    session: Some(session),
                    helper: place::helper(&mount.at, is_made).ok(),
                });
                // It may be another one when it is mounted again.
                lock(&self.found).remove(&mount.what);
                Ok(())
            }
            Err(error) => {
                self.unmade(&mount.at);
                Err(Problem::other(format!(
                    "Drive can't be shown there. It needs the system's FUSE (the package fuse3) \
                     for it. ({error})"
                )))
            }
        }
    }

    /// Removes a place if it was made for a mount.
    fn unmade(&mut self, at: &Path) {
        if let Some(found) = self.made.iter().position(|made| made == at) {
            self.made.remove(found);
            place::remove(at);
        }
    }

    /// What the service says an item is. It is asked in a task: a slow service
    /// must not hold up the other mounts.
    fn item(&self, spot: &Spot) -> Option<Result<Item, Problem>> {
        let Spot::Item(account, id) = spot else {
            return None;
        };
        let mut found = lock(&self.found);
        match found.get(spot) {
            Some(Some(Ok(item))) => return Some(Ok(item.clone())),
            Some(Some(Err(problem))) => {
                let problem = problem.clone();
                // The next time it is asked again.
                found.remove(spot);
                return Some(Err(problem));
            }
            Some(None) => return None,
            None => {}
        }
        found.insert(spot.clone(), None);
        let (all, looked) = (Arc::clone(&self.found), Arc::clone(&self.looked));
        let (world, spot) = (Arc::clone(&self.world), spot.clone());
        let (account, id) = (account.clone(), id.clone());
        tokio::spawn(async move {
            let item = async { world.hub.files(&account).await?.item(&id).await };
            let item = world.patiently(item).await;
            if let Some(place) = lock(&all).get_mut(&spot) {
                *place = Some(item);
            }
            looked.notify_one();
        });
        None
    }

    fn write(&self, states: &[(Mount, MountState)]) {
        let mounts = states.iter().map(|(mount, state)| {
            let problem = match state {
                MountState::Shown => None,
                MountState::Problem(problem) => Some(problem.to_string()),
            };
            (mount.clone(), problem)
        });
        let told = Told {
            mounts: mounts.collect(),
            made: self.made.clone(),
        };
        let written = serde_json::to_vec(&told).map_err(std::io::Error::from);
        if let Err(error) = written.and_then(|text| write_private(&self.told, &text)) {
            tracing::warn!(%error, "can't tell other processes about the mounts");
        }
    }
}

impl Drop for All {
    fn drop(&mut self) {
        self.active.clear();
        for at in std::mem::take(&mut self.made) {
            place::remove(&at);
        }
        let _ = std::fs::remove_file(&self.told);
        self.mounts.tell([]);
    }
}
