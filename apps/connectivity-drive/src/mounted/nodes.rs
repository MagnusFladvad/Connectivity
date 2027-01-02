//! The numbers and names of what a mount shows.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use accounts_client::{AccountId, AccountInfo};

use super::drafts::Spot;
use super::world::{Folder, Listing};
use crate::files::{local_name, numbered};
use crate::{Item, ItemId, Kind};

/// The number of what is mounted.
pub(super) const TOP: u64 = 1;

pub(super) struct Nodes {
    pub(super) all: HashMap<u64, Node>,
    pub(super) next: u64,
}

/// Something that is shown. It keeps its number when it gets another name.
pub(super) struct Node {
    pub(super) name: String,
    pub(super) what: What,
    /// What is in it, by the names that are shown.
    pub(super) inside: HashMap<String, u64>,
    /// What `inside` was made of.
    seen: Option<(Arc<Listing>, u64)>,
    /// It was deleted or replaced. Programs may still have it open.
    pub(super) gone: bool,
    /// Held while its content is brought here to be changed.
    pub(super) making: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Clone)]
pub(super) enum What {
    /// The folder with a folder for each account.
    Accounts,
    /// A folder; without an item, the top one of an account.
    Folder(AccountId, Option<Box<Item>>),
    File(Box<Shown>),
}

/// A file that is shown.
#[derive(Clone)]
pub(super) struct Shown {
    /// Where it is at the service.
    pub(super) spot: Spot,
    /// What the service has there. `None` if it has nothing yet.
    pub(super) item: Option<Item>,
    /// An upload finds the file by its name. It must be the only one of this
    /// name, and one that files on this computer can have.
    pub(super) may_change: bool,
}

impl Nodes {
    pub(super) fn add(&mut self, folder: u64, name: String, what: What) -> u64 {
        let number = self.next;
        self.next += 1;
        self.all.insert(number, Node::new(name.clone(), what));
        self.place(folder, name, number);
        number
    }

    /// Shows a node in a folder. Another one of that name is gone then.
    pub(super) fn place(&mut self, folder: u64, name: String, number: u64) {
        if let Some(node) = self.all.get_mut(&number) {
            node.name.clone_from(&name);
        }
        let before = self
            .all
            .get_mut(&folder)
            .and_then(|folder| folder.inside.insert(name, number));
        if let Some(before) = before.filter(|before| *before != number) {
            self.end(before);
        }
    }

    pub(super) fn end(&mut self, number: u64) {
        if let Some(node) = self.all.get_mut(&number) {
            node.gone = true;
        }
    }

    /// Takes a node out of a folder.
    pub(super) fn remove(&mut self, folder: u64, number: u64) {
        let name = self.all.get(&number).map(|node| node.name.clone());
        if let (Some(folder), Some(name)) = (self.all.get_mut(&folder), name)
            && folder.inside.get(&name) == Some(&number)
        {
            folder.inside.remove(&name);
        }
    }

    pub(super) fn inside(&self, folder: u64) -> Vec<(u64, &Node)> {
        let numbers = self.all.get(&folder).map(|folder| folder.inside.values());
        numbers
            .into_iter()
            .flatten()
            .filter_map(|number| Some((*number, self.all.get(number)?)))
            .collect()
    }

    /// A name for something in a folder that differs from the others there, not
    /// only in capital letters.
    fn free_name(taken: &mut HashSet<String>, name: &str, is_folder: bool) -> String {
        let mut name = local_name(name);
        if taken.contains(&name.to_lowercase()) {
            name = numbered(&name, is_folder, |name| taken.contains(name));
        }
        taken.insert(name.to_lowercase());
        name
    }

    /// Makes a folder show what the service and the drafts say. What was shown
    /// before keeps its number, and its name as long as it isn't renamed.
    pub(super) fn update(
        &mut self,
        number: u64,
        folder: &Folder,
        listing: &Arc<Listing>,
        (changes, drafts): (u64, Vec<String>),
    ) {
        let seen = self.all.get(&number).and_then(|node| node.seen.as_ref());
        if seen.is_some_and(|(seen, then)| Arc::ptr_eq(seen, listing) && *then == changes) {
            return;
        }
        let mut count: HashMap<&str, usize> = HashMap::new();
        for item in &listing.items {
            *count.entry(&item.name).or_default() += 1;
        }
        let what = |item: &Item| match item.kind {
            Kind::Folder => What::Folder(folder.0.clone(), Some(Box::new(item.clone()))),
            _ => What::File(Box::new(Shown {
                spot: Spot {
                    folder: folder.clone(),
                    name: item.name.clone(),
                },
                may_change: count.get(item.name.as_str()) == Some(&1)
                    && local_name(&item.name) == item.name,
                item: Some(item.clone()),
            })),
        };
        let mut by_id: HashMap<ItemId, u64> = HashMap::new();
        let mut by_name: HashMap<String, u64> = HashMap::new();
        for (number, node) in self.inside(number) {
            match &node.what {
                What::Folder(_, Some(item)) => drop(by_id.insert(item.id.clone(), number)),
                What::File(shown) => match &shown.item {
                    Some(item) => drop(by_id.insert(item.id.clone(), number)),
                    None => drop(by_name.insert(shown.spot.name.clone(), number)),
                },
                _ => {}
            }
        }
        let mut new = Vec::new();
        for item in &listing.items {
            if !matches!(item.kind, Kind::File | Kind::Folder) {
                continue;
            }
            let known = by_id.remove(&item.id).or_else(|| {
                let is_file = item.kind == Kind::File;
                is_file.then(|| by_name.remove(&item.name)).flatten()
            });
            let node = known.and_then(|known| Some((known, self.all.get_mut(&known)?)));
            let Some((known, node)) = node else {
                new.push((None, item));
                continue;
            };
            let before = match &node.what {
                What::Folder(_, Some(item)) => Some(item.name.clone()),
                What::File(shown) => Some(shown.spot.name.clone()),
                _ => None,
            };
            node.what = what(item);
            if before.as_ref() != Some(&item.name) {
                new.push((Some(known), item));
            }
        }
        // What the service doesn't have: it is here only, or nowhere.
        let drafts: HashSet<String> = drafts.into_iter().collect();
        for left in by_id.into_values().chain(by_name.into_values()) {
            if let Some(Node {
                what: What::File(shown),
                ..
            }) = self.all.get_mut(&left)
                && drafts.contains(&shown.spot.name)
            {
                shown.item = None;
                shown.may_change = true;
            } else {
                self.remove(number, left);
                self.end(left);
            }
        }
        for (known, _) in &new {
            if let Some(known) = known {
                self.remove(number, *known);
            }
        }
        self.add_new(number, folder, new, &drafts, what);
        if let Some(node) = self.all.get_mut(&number) {
            node.seen = Some((Arc::clone(listing), changes));
        }
    }

    /// Shows what is new in a folder, or has a new name there, and the drafts
    /// that the service has nothing of.
    fn add_new(
        &mut self,
        number: u64,
        folder: &Folder,
        mut new: Vec<(Option<u64>, &Item)>,
        drafts: &HashSet<String>,
        what: impl Fn(&Item) -> What,
    ) {
        // In an order, so that the numbers are the same the next time.
        new.sort_by(|(_, a), (_, b)| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        let inside = self.inside(number);
        let here: HashSet<&str> = inside
            .iter()
            .filter_map(|(_, node)| match &node.what {
                What::File(shown) => Some(shown.spot.name.as_str()),
                _ => None,
            })
            .chain(new.iter().map(|(_, item)| item.name.as_str()))
            .collect();
        let only_here: Vec<String> = drafts
            .iter()
            .filter(|name| !here.contains(name.as_str()))
            .cloned()
            .collect();
        if !new.is_empty() || !only_here.is_empty() {
            let mut taken: HashSet<String> = inside
                .iter()
                .map(|(_, node)| node.name.to_lowercase())
                .collect();
            for (known, item) in new {
                let name = Self::free_name(&mut taken, &item.name, item.is_folder());
                match known {
                    Some(known) => self.place(number, name, known),
                    None => drop(self.add(number, name, what(item))),
                }
            }
            for online in only_here {
                let name = Self::free_name(&mut taken, &online, false);
                let shown = Shown::only_here(folder, online);
                self.add(number, name, What::File(Box::new(shown)));
            }
        }
    }

    /// Makes the folder of folders show these accounts.
    pub(super) fn update_accounts(&mut self, accounts: &[AccountInfo]) {
        let mut taken = HashSet::new();
        let mut wanted: HashMap<AccountId, String> = HashMap::new();
        for account in accounts {
            let name = format!("{} ({})", account.email, account.service.name());
            let name = Self::free_name(&mut taken, &name, true);
            wanted.insert(account.id.clone(), name);
        }
        let shown: Vec<(u64, AccountId, String)> = self
            .inside(TOP)
            .into_iter()
            .filter_map(|(number, node)| match &node.what {
                What::Folder(account, _) => Some((number, account.clone(), node.name.clone())),
                _ => None,
            })
            .collect();
        for (number, account, name) in shown {
            if wanted.get(&account) == Some(&name) {
                wanted.remove(&account);
            } else {
                self.remove(TOP, number);
                self.end(number);
            }
        }
        for account in accounts {
            if let Some(name) = wanted.remove(&account.id) {
                self.add(TOP, name, What::Folder(account.id.clone(), None));
            }
        }
    }
}

impl Node {
    pub(super) fn new(name: String, what: What) -> Self {
        Self {
            name,
            what,
            inside: HashMap::new(),
            seen: None,
            gone: false,
            making: Arc::default(),
        }
    }
}

impl Shown {
    pub(super) fn only_here(folder: &Folder, name: String) -> Self {
        Self {
            spot: Spot {
                folder: folder.clone(),
                name,
            },
            item: None,
            may_change: true,
        }
    }
}
