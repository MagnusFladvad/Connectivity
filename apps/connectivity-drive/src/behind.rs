//! What is behind Drive's window and its tools for assistants.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use accounts_client::{AccountId, AccountInfo, Accounts};
use app_core::Behind;
use futures_util::future::join_all;

use crate::handed::Handed;
use crate::opened::Opener;
use crate::{Choices, DriveService, Hub, Kept, Problem, Transfers};

/// The accounts' files and everything that is done with them.
pub struct Drive {
    /// The accounts' files.
    pub hub: Arc<Hub>,
    /// The transfers.
    pub transfers: Transfers,
    /// What other programs get.
    pub handed: Handed,
    /// The user's choices.
    pub choices: Choices,
    /// The files that are kept on this computer.
    pub kept: Kept,
    /// Until where the changes of each account are known.
    seen: Mutex<HashMap<AccountId, String>>,
}

impl Drive {
    /// Uses these accounts.
    #[must_use]
    pub fn new(hub: Arc<Hub>) -> Self {
        Self::with(hub, Opener::of_user())
    }

    /// Opens files with this opener.
    #[must_use]
    pub fn with(hub: Arc<Hub>, opener: Opener) -> Self {
        let (choices, kept) = (Choices::of(hub.folder()), Kept::of(hub.folder()));
        Self {
            handed: Handed::new(Arc::clone(&hub), opener.under()),
            transfers: Transfers::with(Arc::clone(&hub), opener, choices.clone(), kept.clone()),
            choices,
            kept,
            seen: Mutex::default(),
            hub,
        }
    }

    /// Whether an account changed since this was asked last. The first time
    /// only notes from where to look.
    async fn changed(&self, id: &AccountId, files: &dyn DriveService) -> Result<bool, Problem> {
        let seen = || self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let since = seen().get(id).cloned();
        let found = files.changes(since.as_deref()).await?;
        seen().insert(id.clone(), found.next);
        Ok(since.is_some() && (found.everything || !found.changes.is_empty()))
    }
}

impl Behind for Drive {
    type Problem = Problem;

    async fn connect() -> Result<Self, Problem> {
        let hub = Hub::connect().await?;
        clean(hub.folder());
        Ok(Self::new(Arc::new(hub)))
    }

    fn accounts_client(&self) -> &Accounts {
        self.hub.accounts_client()
    }

    fn forget_gone(&self, accounts: &[AccountInfo]) {
        self.hub.forget_gone(accounts);
    }

    async fn refresh(&self) -> Result<bool, Problem> {
        let opened = self.hub.opened();
        let asked = opened.iter().map(async |(id, files)| {
            self.changed(id, files.as_ref())
                .await
                .unwrap_or_else(|problem| {
                    tracing::info!(%problem, "can't look for changes");
                    false
                })
        });
        Ok(join_all(asked).await.contains(&true))
    }
}

/// Where earlier versions of Drive kept files that were sent by a browser, were
/// opened, or were packed for a browser.
const OLD: [&str; 3] = ["received", "opened", "packed"];

/// Deletes what earlier versions left behind. What is less than a day old may
/// be in use by the program that opened it.
fn clean(folder: &Path) {
    for name in OLD {
        for entry in std::fs::read_dir(folder.join(name))
            .into_iter()
            .flatten()
            .flatten()
        {
            let changed = entry.metadata().and_then(|about| about.modified());
            let age = changed.ok().and_then(|time| time.elapsed().ok());
            if age.is_some_and(|age| age > Duration::from_hours(24))
                && let Err(error) = std::fs::remove_dir_all(entry.path())
            {
                tracing::warn!(%error, "can't clean up {name}");
            }
        }
    }
}
