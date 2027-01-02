//! What all mounts share: what is in the folders at the services, the files on
//! their way here, and what programs wrote that is not uploaded yet.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use accounts_client::{AccountId, AccountInfo};
use futures_util::future::join_all;
use tokio::sync::Notify;

use super::drafts::Drafts;
use super::lock;
use super::source::Fetches;
use crate::{Choices, DriveService, Hub, Item, ItemId, Kept, Problem, Storage, Transfers};

/// How long a listing counts.
pub(super) const FRESH: Duration = Duration::from_secs(30);
/// How often to read a folder that changes all the time.
const AGAIN: u32 = 4;

/// How long things may take. Tests are quicker.
#[derive(Clone)]
pub(super) struct Ways {
    /// How long a file waits for its upload after it was closed: many programs
    /// give it another name right then.
    pub(super) delay: Duration,
    /// How long a program waits while nothing comes from the service.
    pub(super) patience: Duration,
    /// The accounts, where no service can be asked.
    #[cfg(test)]
    pub(super) accounts: Option<Vec<AccountInfo>>,
}

impl Default for Ways {
    fn default() -> Self {
        Self {
            delay: Duration::from_secs(2),
            patience: Duration::from_mins(1),
            #[cfg(test)]
            accounts: None,
        }
    }
}

/// What is in a folder at the service.
pub(super) struct Listing {
    at: Instant,
    pub(super) items: Vec<Item>,
}

/// A folder in an account.
pub(super) type Folder = (AccountId, ItemId);

#[derive(Default)]
struct Known {
    /// Held while the service is asked, so that it is asked once.
    asking: tokio::sync::Mutex<()>,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    listing: Option<Arc<Listing>>,
    /// Counts our own changes: an answer from before one is out of date.
    changes: u64,
}

/// An answer, and when it came.
type Dated<T> = Mutex<Option<(Instant, T)>>;

pub(super) struct World {
    pub(super) hub: Arc<Hub>,
    pub(super) transfers: Transfers,
    pub(super) choices: Choices,
    pub(super) kept: Kept,
    pub(super) ways: Ways,
    pub(super) unsent: PathBuf,
    pub(super) drafts: Drafts,
    pub(super) fetches: Fetches,
    /// Something is to be uploaded, or may be forgotten.
    pub(super) wake: Arc<Notify>,
    /// Numbers for whatever needs one.
    pub(super) next: AtomicU64,
    known: Mutex<HashMap<Folder, Arc<Known>>>,
    accounts: Dated<Arc<Vec<AccountInfo>>>,
    storage: Mutex<HashMap<AccountId, (Instant, Option<Storage>)>>,
    /// Only one process at a time may use what is not uploaded yet. It is let
    /// go when the last program has closed its last file.
    _alone: std::fs::File,
}

impl World {
    /// Goes on with what was not uploaded the last time.
    pub(super) fn start(
        hub: Arc<Hub>,
        transfers: Transfers,
        choices: Choices,
        kept: Kept,
        ways: Ways,
        alone: std::fs::File,
    ) -> Arc<Self> {
        let unsent = hub.folder().join("unsent");
        let world = Arc::new(Self {
            drafts: Drafts::left_in(&unsent),
            unsent,
            hub,
            transfers,
            choices,
            kept,
            ways,
            fetches: Fetches::default(),
            wake: Arc::default(),
            next: AtomicU64::new(1),
            known: Mutex::default(),
            accounts: Mutex::default(),
            storage: Mutex::default(),
            _alone: alone,
        });
        tokio::spawn(super::drafts::follow(Arc::downgrade(&world)));
        world
    }

    /// Waits for the service, but not for ever.
    pub(super) async fn patiently<T>(
        &self,
        answer: impl Future<Output = Result<T, Problem>>,
    ) -> Result<T, Problem> {
        tokio::time::timeout(self.ways.patience, answer)
            .await
            .unwrap_or(Err(Problem::from(app_core::Problem::Offline(
                "the service",
            ))))
    }

    pub(super) async fn files(
        &self,
        account: &AccountId,
    ) -> Result<Arc<dyn DriveService>, Problem> {
        self.patiently(self.hub.files(account)).await
    }

    /// The accounts, in the user's order.
    pub(super) async fn accounts(&self) -> Result<Arc<Vec<AccountInfo>>, Problem> {
        #[cfg(test)]
        if let Some(accounts) = &self.ways.accounts {
            return Ok(Arc::new(accounts.clone()));
        }
        let before = lock(&self.accounts).clone();
        if let Some((when, accounts)) = &before
            && when.elapsed() < FRESH
        {
            return Ok(Arc::clone(accounts));
        }
        let accounts = match (self.patiently(self.hub.accounts()).await, before) {
            (Ok(now), _) => Arc::new(now),
            (Err(_), Some((_, before))) => before,
            (Err(problem), None) => return Err(problem),
        };
        *lock(&self.accounts) = Some((Instant::now(), Arc::clone(&accounts)));
        Ok(accounts)
    }

    fn known(&self, folder: &Folder) -> Arc<Known> {
        Arc::clone(lock(&self.known).entry(folder.clone()).or_default())
    }

    /// What is in a folder. The answer may be as old as `age`. If the service
    /// can't be reached, an older one is better than none, unless it must be new.
    pub(super) async fn list(
        &self,
        folder: &Folder,
        age: Duration,
    ) -> Result<Arc<Listing>, Problem> {
        let asked = Instant::now();
        let known = self.known(folder);
        let fitting = || {
            let now = lock(&known.now);
            now.listing
                .clone()
                .filter(|listing| listing.at >= asked || listing.at.elapsed() < age)
        };
        if let Some(listing) = fitting() {
            return Ok(listing);
        }
        let _asking = known.asking.lock().await;
        for round in 1.. {
            if let Some(listing) = fitting() {
                return Ok(listing);
            }
            let (at, before) = (Instant::now(), lock(&known.now).changes);
            let answer = async { self.hub.files(&folder.0).await?.list(&folder.1).await };
            let answer = self.patiently(answer).await;
            let mut now = lock(&known.now);
            match answer {
                Ok(_) if now.changes != before && round < AGAIN => {}
                Ok(items) => {
                    let listing = Arc::new(Listing { at, items });
                    now.listing = Some(Arc::clone(&listing));
                    return Ok(listing);
                }
                Err(problem) => {
                    let is_gone = matches!(problem, Problem::GONE | Problem::NoDrive);
                    let old = now.listing.take().filter(|_| !is_gone);
                    let Some(old) = old else {
                        return Err(problem);
                    };
                    // Not asked again at once: each program would wait.
                    let listing = Arc::new(Listing {
                        at: if age.is_zero() { old.at } else { at },
                        items: old.items.clone(),
                    });
                    now.listing = Some(Arc::clone(&listing));
                    return if age.is_zero() {
                        Err(problem)
                    } else {
                        Ok(listing)
                    };
                }
            }
        }
        unreachable!("the last round answers")
    }

    /// The listing that is known, however old.
    pub(super) fn listed(&self, folder: &Folder) -> Option<Arc<Listing>> {
        lock(&self.known(folder).now).listing.clone()
    }

    /// Notes our own change of a folder in its listing, without asking the
    /// service again: whoever deletes a thousand files would ask a thousand
    /// times for all of them.
    pub(super) fn note(&self, folder: &Folder, change: impl FnOnce(&mut Vec<Item>)) {
        let known = self.known(folder);
        let mut now = lock(&known.now);
        now.changes += 1;
        if let Some(listing) = now.listing.take() {
            let mut items = listing.items.clone();
            change(&mut items);
            now.listing = Some(Arc::new(Listing {
                at: listing.at,
                items,
            }));
        }
    }

    /// Nobody knows what is in a folder now: a change was cut off.
    pub(super) fn forget(&self, folder: &Folder) {
        let known = self.known(folder);
        let mut now = lock(&known.now);
        now.changes += 1;
        now.listing = None;
    }

    /// Puts an item in the service's trash.
    pub(super) async fn trash(&self, folder: &Folder, item: &ItemId) -> Result<(), Problem> {
        let gone = async {
            let files = self.hub.files(&folder.0).await?;
            let each = files.trash(std::slice::from_ref(item)).await?;
            each.into_iter().try_for_each(|(_, result)| result)
        };
        match self.patiently(gone).await {
            Ok(()) => {
                self.note(folder, |items| items.retain(|one| one.id != *item));
                Ok(())
            }
            Err(problem) => {
                self.forget(folder);
                Err(problem)
            }
        }
    }

    /// Gives an item another name, another folder of the same tree, or both.
    pub(super) async fn relocate(
        &self,
        item: &Item,
        from: &Folder,
        to: &Folder,
        name: &str,
    ) -> Result<(), Problem> {
        let going = Box::pin(self.go(item, from, to, name));
        match self.patiently(going).await {
            Ok(()) => {
                let moved = Item {
                    parent: Some(to.1.clone()),
                    name: name.to_owned(),
                    ..item.clone()
                };
                self.note(from, |items| items.retain(|one| one.id != item.id));
                self.note(to, |items| items.push(moved));
                Ok(())
            }
            Err(problem) => {
                self.forget(from);
                self.forget(to);
                Err(problem)
            }
        }
    }

    async fn go(&self, item: &Item, from: &Folder, to: &Folder, name: &str) -> Result<(), Problem> {
        let files = self.hub.files(&from.0).await?;
        let files = &files;
        let go = |folder: ItemId| async move {
            let each = files
                .move_to(std::slice::from_ref(&item.id), &folder)
                .await?;
            each.into_iter().try_for_each(|(_, result)| result)
        };
        if from == to {
            return files.rename(&item.id, name).await;
        }
        if item.name == name {
            return go(to.1.clone()).await;
        }
        // Two steps. Its name on the way must be free in both folders.
        let there = self.list(to, FRESH).await?;
        let here = self.list(from, FRESH).await?;
        let is_in = |listing: &Listing, name: &str| listing.items.iter().any(|i| i.name == name);
        let between = if !is_in(&there, &item.name) {
            item.name.clone()
        } else if !is_in(&here, name) {
            name.to_owned()
        } else {
            format!("{:08x} {name}", rand::random::<u32>())
        };
        if between != item.name {
            files.rename(&item.id, &between).await?;
        }
        let moved = go(to.1.clone()).await;
        if moved.is_err() {
            if between != item.name {
                files.rename(&item.id, &item.name).await?;
            }
            return moved;
        }
        if between != name
            && let Err(problem) = files.rename(&item.id, name).await
        {
            go(from.1.clone()).await?;
            if between != item.name {
                files.rename(&item.id, &item.name).await?;
            }
            return Err(problem);
        }
        Ok(())
    }

    /// How full the accounts are together, as far as they say.
    pub(super) async fn storage(&self, accounts: &[AccountId]) -> Option<Storage> {
        let each = accounts.iter().map(|account| async move {
            let known = lock(&self.storage).get(account).copied();
            if let Some((when, storage)) = known
                && when.elapsed() < FRESH
            {
                return storage;
            }
            let answer = async { self.hub.files(account).await?.storage().await };
            let now = self.patiently(answer).await.ok();
            let now = now.or(known.and_then(|(_, storage)| storage));
            lock(&self.storage).insert(account.clone(), (Instant::now(), now));
            now
        });
        let each = join_all(each).await.into_iter().flatten();
        each.reduce(|one, other| Storage {
            files: one.files.saturating_add(other.files),
            used: one.used.saturating_add(other.used),
            total: one.total.saturating_add(other.total),
        })
    }
}

impl Drop for World {
    /// What is on its way is uploaded again by the next one that is alone.
    fn drop(&mut self) {
        for transfer in self.drafts.on_their_way() {
            self.transfers.cancel(transfer);
        }
    }
}
