//! Every name in a drive, on this computer. The service can't search, because
//! it can't read the names, so the app must know them all.
//!
//! On disk are only the encrypted details as the service sent them, in a file
//! only the user can read; the names exist in memory while the app runs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use proton_api::{EventId, EventType, LinkDetails, LinkId, LinkState};
use proton_drive::{Drive, Listing, Node};
use serde::{Deserialize, Serialize};

use crate::Problem;

/// How long the index is used without asking what changed.
const FRESH: Duration = Duration::from_secs(30);
/// Bumped when the file's content changes shape; an older file is made anew.
const FORMAT: u32 = 1;
/// How many folders are listed before it is told how far the reading is.
const FOLDERS_AT_ONCE: usize = 20;

#[derive(Serialize, Deserialize)]
struct Stored {
    format: u32,
    volume: String,
    cursor: EventId,
    details: Vec<LinkDetails>,
}

struct Known {
    cursor: EventId,
    nodes: HashMap<LinkId, (Node, LinkDetails)>,
    asked: Instant,
}

/// The index of one drive.
pub(crate) struct Index {
    file: Option<PathBuf>,
    known: tokio::sync::Mutex<Option<Known>>,
    /// Asked for by the user, or something here changed: don't wait for
    /// [`FRESH`] to pass.
    stale: Mutex<bool>,
    /// How many names are read so far, while the whole drive is listed.
    so_far: Mutex<Option<usize>>,
}

impl Index {
    /// An index kept in `file`, or only in memory.
    pub fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            known: tokio::sync::Mutex::new(None),
            stale: Mutex::new(false),
            so_far: Mutex::new(None),
        }
    }

    /// Asks what changed the next time the index is used.
    pub fn outdate(&self) {
        *self.stale.lock().expect("never poisoned") = true;
    }

    /// How many names are read so far, while the whole drive is listed.
    pub fn names_read(&self) -> Option<usize> {
        *self.so_far.lock().expect("never poisoned")
    }

    fn tell(&self, so_far: Option<usize>) {
        *self.so_far.lock().expect("never poisoned") = so_far;
    }

    /// Runs `pick` on every item that isn't in the trash, up to date. It goes
    /// on when nobody waits for it any more: listing a drive takes minutes,
    /// and would otherwise start anew each time the user leaves the page.
    pub async fn read<T: Send + 'static>(
        self: &Arc<Self>,
        drive: &Arc<Drive>,
        pick: impl FnOnce(&mut dyn Iterator<Item = &Node>) -> T + Send + 'static,
    ) -> Result<T, Problem> {
        let (index, drive) = (Arc::clone(self), Arc::clone(drive));
        let reading = tokio::spawn(async move { index.read_now(&drive, pick).await });
        reading
            .await
            .map_err(|error| Problem::other(error.to_string()))?
    }

    async fn read_now<T>(
        &self,
        drive: &Drive,
        pick: impl FnOnce(&mut dyn Iterator<Item = &Node>) -> T,
    ) -> Result<T, Problem> {
        let mut known = self.known.lock().await;
        let stale = std::mem::take(&mut *self.stale.lock().expect("never poisoned"));
        let mut changed = false;
        // The computers' folders hang from shares that must be opened first.
        if known.is_none() {
            drive.computers().await?;
            *known = self.load(drive).await?;
        }
        if let Some(have) = &mut *known
            && (stale || have.asked.elapsed() > FRESH)
        {
            {
                match have.update(drive).await? {
                    Updated::Not => {}
                    Updated::Some => changed = true,
                    Updated::TooMuch => *known = None,
                }
            }
        }
        if known.is_none() {
            self.tell(Some(0));
            let walked = Known::walk(drive, |so_far| self.tell(Some(so_far))).await;
            self.tell(None);
            *known = Some(walked?);
            changed = true;
        }
        let known = known.as_ref().expect("walked if there was none");
        if changed && let Err(error) = self.store(drive, known) {
            tracing::warn!(%error, "can't store the index");
        }
        let gone = known.under_trash();
        let mut there = known.nodes.values().map(|(node, _)| node).filter(|node| {
            node.state == LinkState::Active && node.parent_id.is_some() && !gone(node)
        });
        Ok(pick(&mut there))
    }

    async fn load(&self, drive: &Drive) -> Result<Option<Known>, Problem> {
        let Some(stored) = self.file.as_deref().and_then(read_stored) else {
            return Ok(None);
        };
        if stored.format != FORMAT || stored.volume != drive.volume_id().as_str() {
            return Ok(None);
        }
        let read = drive.read_details(stored.details).await?;
        let mut known = Known {
            cursor: stored.cursor,
            nodes: HashMap::new(),
            asked: Instant::now()
                .checked_sub(FRESH * 2)
                .unwrap_or_else(Instant::now),
        };
        known.add(read);
        Ok(Some(known))
    }

    fn store(&self, drive: &Drive, known: &Known) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let stored = Stored {
            format: FORMAT,
            volume: drive.volume_id().as_str().to_owned(),
            cursor: known.cursor.clone(),
            details: known.nodes.values().map(|(_, raw)| raw.clone()).collect(),
        };
        app_core::files::write_private(file, &serde_json::to_vec(&stored)?)
    }
}

fn read_stored(file: &Path) -> Option<Stored> {
    let bytes = std::fs::read(file).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|error| tracing::warn!(%error, "the index can't be read and is made anew"))
        .ok()
}

enum Updated {
    Not,
    Some,
    TooMuch,
}

impl Known {
    /// Lists the whole drive, one level of folders at a time.
    async fn walk(drive: &Drive, tell: impl Fn(usize)) -> Result<Self, Problem> {
        // The cursor first: what changes during the walk is then seen again.
        let cursor = drive.api().latest_volume_event(drive.volume_id()).await?;
        let mut known = Self {
            cursor,
            nodes: HashMap::new(),
            asked: Instant::now(),
        };
        let mut folders = vec![drive.root().link_id.clone()];
        folders.extend(drive.computers().await?.into_iter().map(|c| c.root));
        // The top folders themselves, so that everything else hangs from them.
        known.add(drive.load_nodes(&folders).await?);
        while !folders.is_empty() {
            let mut next = Vec::new();
            for some in folders.chunks(FOLDERS_AT_ONCE) {
                for (_, listing) in drive.list_folders(some).await? {
                    let inside = listing.nodes.iter().filter(|node| node.is_folder());
                    next.extend(inside.map(|node| node.link_id.clone()));
                    known.add(listing);
                }
                tell(known.nodes.len());
            }
            folders = next;
        }
        Ok(known)
    }

    /// Asks what changed since the last time.
    async fn update(&mut self, drive: &Drive) -> Result<Updated, Problem> {
        let mut updated = Updated::Not;
        loop {
            let page = drive
                .api()
                .volume_events(drive.volume_id(), &self.cursor)
                .await?;
            if page.refresh {
                return Ok(Updated::TooMuch);
            }
            let mut ask = Vec::new();
            for event in &page.events {
                updated = Updated::Some;
                // Its keys may have changed with it.
                drive.forget(std::slice::from_ref(event.link_id()));
                if event.event_type == EventType::Delete {
                    self.nodes.remove(event.link_id());
                } else {
                    ask.push(event.link_id().clone());
                }
            }
            if !ask.is_empty() {
                let listing = drive.load_nodes(&ask).await?;
                for gone in &listing.missing {
                    self.nodes.remove(gone);
                }
                self.add(listing);
            }
            self.cursor = page.event_id;
            if !page.more {
                self.asked = Instant::now();
                return Ok(updated);
            }
        }
    }

    fn add(&mut self, listing: Listing) {
        for (node, details) in listing.nodes.into_iter().zip(listing.details) {
            if node.state == LinkState::Draft {
                continue;
            }
            self.nodes.insert(node.link_id.clone(), (node, details));
        }
    }

    /// Tells which items are inside a folder in the trash. They aren't marked
    /// as deleted themselves.
    fn under_trash(&self) -> impl Fn(&Node) -> bool + '_ {
        let trashed: HashSet<&LinkId> = self
            .nodes
            .values()
            .filter(|(node, _)| node.state == LinkState::Trashed)
            .map(|(node, _)| &node.link_id)
            .collect();
        move |node| {
            let mut above = node.parent_id.as_ref();
            // As deep as the drive at most; stops a loop in broken data.
            for _ in 0..self.nodes.len() {
                let Some(id) = above else {
                    return false;
                };
                if trashed.contains(id) {
                    return true;
                }
                above = self
                    .nodes
                    .get(id)
                    .and_then(|(node, _)| node.parent_id.as_ref());
            }
            false
        }
    }
}
