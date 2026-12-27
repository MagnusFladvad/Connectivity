//! What is in an account's folder on this computer: names, numbers for the
//! kernel, and the listings read last. All of it is only in memory.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use accounts_client::AccountId;

use crate::files::{local_name, numbered};
use crate::{DriveService, Hub, Item, ItemId, OpenFile, Problem};

/// The number of the top folder, by the kernel's rule.
pub(super) const TOP: u64 = 1;
/// A folder that is opened again within this time is not asked for again:
/// file managers open one several times to show it once.
const FRESH: Duration = Duration::from_secs(3);
/// A name that isn't there is asked for again after this time. Desktops look
/// for names such as `.directory` in every folder, all the time.
const MISSING: Duration = Duration::from_mins(1);

/// A folder's content when it was read.
pub(super) struct Listing {
    read: Instant,
    /// The names shown, sorted, and their numbers.
    pub entries: Vec<(String, u64)>,
    by_name: HashMap<String, u64>,
}

#[derive(Default)]
struct Nodes {
    /// Item number `n` is at `n - 2`, because the top folder is 1.
    known: Vec<(u64, Item)>,
    by_id: HashMap<ItemId, u64>,
}

/// Read once, however many ask at the same time.
type Slot = Arc<tokio::sync::Mutex<Option<Arc<Listing>>>>;

/// One account's files, as a folder.
pub(super) struct Tree {
    hub: Arc<Hub>,
    account: AccountId,
    nodes: Mutex<Nodes>,
    listings: Mutex<HashMap<u64, Slot>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Tree {
    pub(super) fn new(hub: Arc<Hub>, account: AccountId) -> Self {
        Self {
            hub,
            account,
            nodes: Mutex::default(),
            listings: Mutex::default(),
        }
    }

    /// An item that was listed, and the number of its folder. `None` for the
    /// top folder, too.
    pub(super) fn item(&self, number: u64) -> Option<(u64, Item)> {
        let at = usize::try_from(number.checked_sub(2)?).ok()?;
        lock(&self.nodes).known.get(at).cloned()
    }

    /// What is in a folder now.
    pub(super) async fn list(&self, folder: u64) -> Result<Arc<Listing>, Problem> {
        self.listing(folder, |listing| listing.read.elapsed() < FRESH)
            .await
    }

    /// The number of what has this name in a folder.
    pub(super) async fn find(&self, folder: u64, name: &str) -> Result<Option<u64>, Problem> {
        let listing = self
            .listing(folder, |listing| {
                listing.by_name.contains_key(name) || listing.read.elapsed() < MISSING
            })
            .await?;
        Ok(listing.by_name.get(name).copied())
    }

    /// Opens a file for reading.
    pub(super) async fn open(&self, number: u64) -> Result<Arc<dyn OpenFile>, Problem> {
        let (_, item) = self.item(number).ok_or(Problem::Gone)?;
        let files = self.hub.files(&self.account).await?;
        files.open_file(&item.id).await
    }

    /// The account's files, and a folder's ID among them.
    pub(super) async fn folder(
        &self,
        number: u64,
    ) -> Result<(Arc<dyn DriveService>, ItemId), Problem> {
        let files = self.hub.files(&self.account).await?;
        let id = if number == TOP {
            files.top()
        } else {
            self.item(number).ok_or(Problem::Gone)?.1.id
        };
        Ok((files, id))
    }

    /// Has a folder be asked for again, because something was added to it.
    pub(super) async fn outdate(&self, folder: u64) {
        let slot = Arc::clone(lock(&self.listings).entry(folder).or_default());
        slot.lock().await.take();
    }

    /// The listing read last if it will do, else a new one.
    async fn listing(
        &self,
        folder: u64,
        will_do: impl Fn(&Listing) -> bool,
    ) -> Result<Arc<Listing>, Problem> {
        let slot = Arc::clone(lock(&self.listings).entry(folder).or_default());
        let mut slot = slot.lock().await;
        if let Some(listing) = &*slot
            && will_do(listing)
        {
            return Ok(Arc::clone(listing));
        }
        let (files, id) = self.folder(folder).await?;
        let entries = self.take_in(folder, files.list(&id).await?);
        let listing = Arc::new(Listing {
            read: Instant::now(),
            by_name: entries.iter().cloned().collect(),
            entries,
        });
        *slot = Some(Arc::clone(&listing));
        Ok(listing)
    }

    /// Gives items their numbers. An item keeps its number, also when it is
    /// renamed or moved.
    fn take_in(&self, folder: u64, items: Vec<Item>) -> Vec<(String, u64)> {
        let mut nodes = lock(&self.nodes);
        named(items)
            .into_iter()
            .map(|(name, item)| {
                let next = nodes.known.len() as u64 + 2;
                let number = *nodes.by_id.entry(item.id.clone()).or_insert(next);
                if number == next {
                    nodes.known.push((folder, item));
                } else if let Some(at) = usize::try_from(number - 2).ok()
                    && let Some(known) = nodes.known.get_mut(at)
                {
                    *known = (folder, item);
                }
                (name, number)
            })
            .collect()
    }
}

/// The items with the names they get on this computer, each once: a service may
/// allow the same name twice, or a slash in it.
pub(super) fn named(mut items: Vec<Item>) -> Vec<(String, Item)> {
    // The same order every time, so that numbers stay with their items.
    items.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    let mut taken: HashSet<String> = HashSet::new();
    let mut named = Vec::with_capacity(items.len());
    let mut again = Vec::new();
    for item in items {
        let name = local_name(&item.name);
        if taken.insert(name.clone()) {
            named.push((name, item));
        } else {
            again.push((name, item));
        }
    }
    for (name, item) in again {
        let mut number = 2;
        while !taken.insert(numbered(&name, number)) {
            number += 1;
        }
        named.push((numbered(&name, number), item));
    }
    named.sort_by(|(a, _), (b, _)| a.cmp(b));
    named
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use crate::testing::item;

    #[test]
    fn every_name_is_shown_once_and_stays_with_its_item() {
        let with_id = |name: &str, id: &str| {
            let mut one = item(name, Kind::File);
            one.id = ItemId::new("my", id);
            one
        };
        let items = vec![
            with_id("a.txt", "2"),
            with_id("a.txt", "1"),
            with_id("a (2).txt", "3"),
            with_id("x/y", "4"),
            with_id("..", "5"),
        ];
        let show = |items: Vec<Item>| -> Vec<(String, String)> {
            let named = named(items).into_iter();
            named.map(|(name, item)| (name, item.id.item)).collect()
        };
        let expected = [
            ("_..", "5"),
            ("a (2).txt", "3"),
            ("a (3).txt", "2"),
            ("a.txt", "1"),
            ("x_y", "4"),
        ];
        let expected = expected.map(|(name, id)| (name.to_owned(), id.to_owned()));
        assert_eq!(show(items.clone()), expected);
        assert_eq!(show(items.into_iter().rev().collect()), expected);
    }
}
