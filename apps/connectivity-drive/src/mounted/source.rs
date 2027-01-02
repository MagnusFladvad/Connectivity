//! The content of files that are at the service only. However many programs read
//! one, it is downloaded once.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};

use accounts_client::AccountId;
use tokio::io::AsyncWrite;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use super::lock;
use super::world::World;
use crate::{Filling, Item, ItemId, Problem, Spot};

/// One version of a file.
type Which = (AccountId, ItemId, String);

/// What is being read now.
#[derive(Default)]
pub(super) struct Fetches {
    open: Mutex<HashMap<Which, Weak<Fetch>>>,
    /// The sizes of files for which the service said another one.
    sizes: Mutex<HashMap<Which, u64>>,
}

fn which(account: &AccountId, item: &Item) -> Which {
    let version = item.version.clone();
    let version = version.unwrap_or_else(|| format!("{} {:?}", item.changed, item.size));
    (account.clone(), item.id.clone(), version)
}

/// Where a file's bytes come from.
#[derive(Clone)]
pub(super) enum Source {
    /// A copy that stays on this computer.
    Kept(Arc<File>),
    /// The service.
    Fetched(Arc<Fetch>),
}

impl Source {
    pub(super) async fn read(&self, offset: u64, size: u32) -> Result<Vec<u8>, Problem> {
        match self {
            Self::Kept(file) => read_here(Arc::clone(file), offset, size).await,
            Self::Fetched(fetch) => fetch.read(offset, size).await,
        }
    }

    /// The file, once all of it is here.
    pub(super) async fn whole(&self) -> Result<Arc<File>, Problem> {
        match self {
            Self::Kept(file) => Ok(Arc::clone(file)),
            Self::Fetched(fetch) => {
                let mut state = fetch.state.clone();
                let state = state.wait_for(|state| state.ended.is_some()).await;
                let state = state.map_err(|_| Problem::Cancelled)?;
                match (&state.file, &state.ended) {
                    (Some(file), Some(Ok(()))) => Ok(Arc::clone(file)),
                    (_, Some(Err(problem))) => Err(problem.clone()),
                    _ => Err(Problem::Cancelled),
                }
            }
        }
    }
}

/// Reads from a file on this computer. At its end there are fewer bytes.
pub(super) async fn read_here(file: Arc<File>, offset: u64, size: u32) -> Result<Vec<u8>, Problem> {
    let read = tokio::task::spawn_blocking(move || {
        let mut bytes = vec![0; size as usize];
        let mut here = 0;
        while here < bytes.len() {
            match file.read_at(&mut bytes[here..], offset + here as u64)? {
                0 => break,
                read => here += read,
            }
        }
        bytes.truncate(here);
        Ok(bytes)
    });
    read.await.map_err(|_| Problem::Cancelled)?
}

/// How far a download is.
#[derive(Default)]
struct State {
    file: Option<Arc<File>>,
    here: u64,
    ended: Option<Result<(), Problem>>,
}

/// A file on its way. It stops when nobody reads it any more.
pub(super) struct Fetch {
    state: watch::Receiver<State>,
    /// How many bytes there should be, if the service knows.
    told: Option<u64>,
    task: AbortHandle,
}

impl Drop for Fetch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fetch {
    /// The last bytes come only once all is known to be right, so that nobody
    /// takes a broken file for whole.
    async fn read(&self, offset: u64, size: u32) -> Result<Vec<u8>, Problem> {
        let end = offset + u64::from(size);
        let mut state = self.state.clone();
        let file = {
            let state = state
                .wait_for(|state| {
                    let is_before_last = self.told.is_some_and(|told| end < told);
                    state.ended.is_some()
                        || end < state.here
                        || (end == state.here && is_before_last)
                })
                .await
                .map_err(|_| Problem::Cancelled)?;
            if let Some(ended) = &state.ended {
                ended.clone()?;
                // The system cuts a file where it was told that it ends, and a
                // program would take the part for the whole. It is right the
                // next time. If there are fewer bytes, the file just ends.
                if self
                    .told
                    .is_some_and(|told| state.here > told && end >= told)
                {
                    return Err(Problem::Changed);
                }
            }
            state.file.clone().ok_or(Problem::Cancelled)?
        };
        read_here(file, offset, size).await
    }
}

enum To {
    /// A file without a name.
    Passing(File),
    /// A copy that stays.
    Kept(Filling),
}

/// Writes what comes, and tells how much is there.
struct Writing {
    to: To,
    tell: Arc<watch::Sender<State>>,
}

impl AsyncWrite for Writing {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let written = match &mut self.to {
            To::Passing(file) => file.write(bytes)?,
            To::Kept(filling) => std::task::ready!(Pin::new(filling).poll_write(cx, bytes))?,
        };
        self.tell.send_modify(|state| state.here += written as u64);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl World {
    /// The size that programs are told.
    pub(super) fn size(&self, account: &AccountId, item: &Item) -> Option<u64> {
        let sizes = lock(&self.fetches.sizes);
        if sizes.is_empty() {
            return item.size;
        }
        sizes.get(&which(account, item)).copied().or(item.size)
    }

    /// The content of a file as it is at the service.
    pub(super) fn source(self: &Arc<Self>, account: &AccountId, item: &Item) -> Source {
        if let Some(copy) = self.kept.open(account, item) {
            return Source::Kept(Arc::new(copy));
        }
        let which = which(account, item);
        let told = self.size(account, item);
        let mut open = lock(&self.fetches.open);
        if let Some(fetch) = open.get(&which).and_then(Weak::upgrade) {
            // One that failed, or that goes by a wrong size, is tried again by who
            // opens it again.
            let failed = matches!(fetch.state.borrow().ended, Some(Err(_)));
            if !failed && fetch.told == told {
                return Source::Fetched(fetch);
            }
        }
        open.retain(|_, fetch| fetch.strong_count() > 0);
        let (tell, state) = watch::channel(State::default());
        let (world, tell) = (Arc::clone(self), Arc::new(tell));
        let (account, item, key) = (account.clone(), item.clone(), which.clone());
        let task = tokio::spawn(async move {
            let mut watched = tell.subscribe();
            let stalled = async {
                // For as long as something comes within the time.
                while let Ok(Ok(())) =
                    tokio::time::timeout(world.ways.patience, watched.changed()).await
                {
                }
            };
            let result = tokio::select! {
                result = world.fetch(&account, &item, &tell) => result,
                () = stalled => Err(Problem::from(app_core::Problem::Offline("the service"))),
            };
            if let Err(problem) = &result {
                tracing::warn!(%problem, "can't read a file for another program");
            }
            let here = tell.borrow().here;
            if result.is_ok() && told != Some(here) {
                lock(&world.fetches.sizes).insert(key, here);
            }
            tell.send_modify(|state| state.ended = Some(result));
        });
        let fetch = Arc::new(Fetch {
            state,
            told,
            task: task.abort_handle(),
        });
        open.insert(which, Arc::downgrade(&fetch));
        Source::Fetched(fetch)
    }

    async fn fetch(
        &self,
        account: &AccountId,
        item: &Item,
        tell: &Arc<watch::Sender<State>>,
    ) -> Result<(), Problem> {
        let files = self.hub.files(account).await?;
        let filling = if item.version.is_some() && self.keeps(account, item).await {
            self.kept.fill(account, item).ok()
        } else {
            None
        };
        let (to, file) = if let Some(filling) = filling {
            let file = filling.reader()?;
            (To::Kept(filling), file)
        } else {
            std::fs::create_dir_all(self.hub.folder())?;
            let file = tempfile::tempfile_in(self.hub.folder())?;
            (To::Passing(file.try_clone()?), file)
        };
        tell.send_modify(|state| state.file = Some(Arc::new(file)));
        let mut writing = Writing {
            to,
            tell: Arc::clone(tell),
        };
        files.download(&item.id, None, &mut writing).await?;
        if let To::Kept(filling) = writing.to {
            // The service gives what the file is now. If it changed since it was
            // listed, this is no copy of the version that was asked for.
            let now = files.item(&item.id).await;
            if now.is_ok_and(|now| now.version == item.version)
                && let Err(problem) = filling.finish()
            {
                tracing::warn!(%problem, "can't keep a copy of a file");
            }
        }
        Ok(())
    }

    /// Whether the rule that counts for a file keeps its copy.
    async fn keeps(&self, account: &AccountId, item: &Item) -> bool {
        let rules = self.choices.now().rules;
        let is_inside = rules
            .all()
            .iter()
            .any(|(spot, _)| matches!(spot, Spot::Item(of, _) if of == account));
        // Without a rule for a folder or file there, nobody has to ask where
        // this one is.
        let (top, above) = if is_inside {
            let way = async {
                let files = self.hub.files(account).await?;
                Ok((files.top(), files.above(&item.id).await?))
            };
            match self.patiently(way).await {
                Ok(way) => way,
                Err(_) => return false,
            }
        } else {
            (item.id.clone(), Vec::new())
        };
        let above: Vec<ItemId> = above.into_iter().map(|folder| folder.id).collect();
        let way_up = Spot::way_up(account, &top, &above, &item.id);
        rules.nearest(&way_up).0.keeps()
    }
}
