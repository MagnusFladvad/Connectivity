//! Every account's files together. When one account fails, the others go on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Instant;

use accounts_client::{AccountId, AccountInfo, Accounts, App};
use futures_util::future::join_all;
use tokio::sync::Mutex;

use crate::files::write_private;
use crate::services::{self, Opening};
use crate::{DriveService, Invitation, Item, Problem, SavedLink};

/// A view of several accounts together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// The files that changed last.
    Recent,
    /// What the accounts share.
    SharedByMe,
    /// What others share with them.
    SharedWithMe,
    /// What is in their trash.
    Deleted,
    /// What has these words in its name.
    Search(String),
}

/// Which accounts a question is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Whom {
    All,
    /// Those that the user wants in views of several accounts.
    InCombined,
}

/// What several accounts answered.
#[derive(Clone, Debug)]
pub struct Together<T> {
    /// What each found, with its account.
    pub found: Vec<(AccountInfo, T)>,
    /// The accounts that couldn't answer, and why.
    pub failed: Vec<(AccountInfo, Problem)>,
}

/// The files of every account Drive may use.
pub struct Hub {
    accounts: Accounts,
    folder: PathBuf,
    open: std::sync::Mutex<HashMap<AccountId, Arc<Mutex<Slot>>>>,
    naming: std::sync::Mutex<()>,
}

/// An account's files, opened once. Each account has its own, so that a slow
/// one doesn't hold up the others.
#[derive(Default)]
struct Slot {
    files: Option<Arc<dyn DriveService>>,
    /// When opening failed last, and why.
    failed: Option<(Instant, Problem)>,
}

impl Hub {
    /// Uses the accounts in Connectivity, and starts its service if need be.
    pub async fn connect() -> Result<Self, Problem> {
        let accounts = Accounts::connect(App::Drive).await?;
        Ok(Self::new(accounts, crate::files::data_folder()))
    }

    /// Uses these accounts, and keeps the app's own files in `folder`.
    #[must_use]
    pub fn new(accounts: Accounts, folder: PathBuf) -> Self {
        Self {
            accounts,
            folder,
            open: std::sync::Mutex::default(),
            naming: std::sync::Mutex::default(),
        }
    }

    /// The way to Accounts.
    #[must_use]
    pub fn accounts_client(&self) -> &Accounts {
        &self.accounts
    }

    /// The app's folder for its own files.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The accounts, in the user's order.
    pub async fn accounts(&self) -> Result<Vec<AccountInfo>, Problem> {
        Ok(self.accounts.list().await?)
    }

    /// The first account, for a place that names none.
    pub async fn first_account(&self) -> Result<AccountInfo, Problem> {
        let first = self.accounts().await?.into_iter().next();
        first.ok_or_else(|| {
            Problem::Account("There is no account yet. Add one in Connectivity.".to_owned())
        })
    }

    /// The account with this name, address or ID.
    pub async fn find_account(&self, given: &str) -> Result<AccountInfo, Problem> {
        let listed = self.accounts().await?;
        if let Some(exact) = listed.iter().find(|a| a.id.0 == given) {
            return Ok(exact.clone());
        }
        let mut fitting = listed.into_iter().filter(|a| {
            a.name.to_lowercase() == given.to_lowercase() || a.email.eq_ignore_ascii_case(given)
        });
        match (fitting.next(), fitting.next()) {
            (Some(account), None) => Ok(account),
            (Some(_), Some(_)) => Err(Problem::Account(format!(
                "Several accounts are called {given}. Use the address."
            ))),
            (None, _) => Err(Problem::Account(format!("There is no account {given}."))),
        }
    }

    /// An account's files.
    pub async fn files(&self, account: &AccountId) -> Result<Arc<dyn DriveService>, Problem> {
        let asked = Instant::now();
        let slot = Arc::clone(self.slots().entry(account.clone()).or_default());
        // Held while opening, so that two views don't open it twice.
        let mut slot = slot.lock().await;
        if let Some(files) = &slot.files {
            return Ok(Arc::clone(files));
        }
        // Whoever waited for an attempt that failed gets its answer.
        if let Some((when, problem)) = &slot.failed
            && *when >= asked
        {
            return Err(problem.clone());
        }
        match self.open(account).await {
            Ok(files) => {
                slot.files = Some(Arc::clone(&files));
                Ok(files)
            }
            Err(problem) => {
                slot.failed = Some((Instant::now(), problem.clone()));
                Err(problem)
            }
        }
    }

    /// Uses these files for an account, instead of opening it.
    #[cfg(test)]
    pub(crate) fn put(&self, account: &AccountId, files: Arc<dyn DriveService>) {
        let slot = Slot {
            files: Some(files),
            failed: None,
        };
        self.slots()
            .insert(account.clone(), Arc::new(Mutex::new(slot)));
    }

    fn slots(&self) -> MutexGuard<'_, HashMap<AccountId, Arc<Mutex<Slot>>>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn open(&self, account: &AccountId) -> Result<Arc<dyn DriveService>, Problem> {
        let service = self.find_account(&account.0).await?.service;
        let with = Opening {
            accounts: &self.accounts,
            account,
            client_uid: &self.client_uid()?,
            index: self.folder.join(format!("index-{account}.json")),
        };
        services::open(service, with).await
    }

    /// The page of an item at its service. Nothing is opened for it.
    #[must_use]
    pub fn web_page(&self, account: &AccountId, item: &Item) -> Option<String> {
        let slot = Arc::clone(self.slots().get(account)?);
        // Taken only while the account is opened for the first time.
        let slot = slot.try_lock().ok()?;
        slot.files.as_ref()?.web_page(item)
    }

    /// Names this install to the service, so that uploads it left behind can
    /// be told from those of another device.
    fn client_uid(&self) -> Result<String, Problem> {
        // One at a time, or two accounts opened at once would make two names.
        let _alone = self.naming.lock().unwrap_or_else(PoisonError::into_inner);
        let file = self.folder.join("install-id");
        if let Ok(known) = std::fs::read_to_string(&file)
            && !known.trim().is_empty()
        {
            return Ok(known.trim().to_owned());
        }
        let new = format!("{:032x}", rand::random::<u128>());
        write_private(&file, new.as_bytes())?;
        Ok(new)
    }

    /// Forgets what belongs to accounts that are gone from Accounts, on this
    /// computer.
    pub async fn forget_gone(&self) -> Result<(), Problem> {
        let listed = self.accounts().await?;
        let here = |id: &str| listed.iter().any(|a| a.id.0 == id);
        self.slots().retain(|id, _| here(&id.0));
        let Ok(stored) = std::fs::read_dir(&self.folder) else {
            return Ok(());
        };
        for entry in stored.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let index = name.strip_prefix("index-");
            let account = index.and_then(|rest| rest.strip_suffix(".json"));
            if account.is_some_and(|id| !here(id)) {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Asks several accounts the same, all at once.
    async fn ask<T, F>(
        &self,
        whom: Whom,
        question: impl Fn(Arc<dyn DriveService>) -> F,
    ) -> Result<Together<T>, Problem>
    where
        F: Future<Output = Result<Vec<T>, Problem>>,
    {
        let mut accounts = self.accounts().await?;
        accounts.retain(|account| whom == Whom::All || account.in_combined);
        let asked = accounts.into_iter().map(|account| {
            let question = &question;
            async move {
                let answer = match self.files(&account.id).await {
                    Ok(files) => question(files).await,
                    Err(problem) => Err(problem),
                };
                (account, answer)
            }
        });
        let mut together = Together {
            found: Vec::new(),
            failed: Vec::new(),
        };
        for (account, answer) in join_all(asked).await {
            match answer {
                Ok(found) => together
                    .found
                    .extend(found.into_iter().map(|one| (account.clone(), one))),
                Err(problem) => together.failed.push((account, problem)),
            }
        }
        Ok(together)
    }

    /// A view of all accounts together.
    pub async fn view(&self, view: &View) -> Result<Together<Item>, Problem> {
        // The trash and what is shared have no other place in the app.
        let whom = match view {
            View::Recent | View::Search(_) => Whom::InCombined,
            View::SharedByMe | View::SharedWithMe | View::Deleted => Whom::All,
        };
        let mut together = self
            .ask(whom, |files| async move {
                match view {
                    View::Recent => files.recent().await,
                    View::SharedByMe => files.shared_by_me().await,
                    View::SharedWithMe => files.shared_with_me().await,
                    View::Deleted => files.trashed().await,
                    View::Search(text) => files.search(text).await,
                }
            })
            .await?;
        let found = &mut together.found;
        match view {
            View::Recent => found.sort_by_key(|(_, item)| std::cmp::Reverse(item.touched)),
            View::Deleted => found.sort_by_key(|(_, item)| std::cmp::Reverse(item.deleted)),
            View::SharedByMe | View::SharedWithMe => {
                found.sort_by_key(|(_, item)| item.name.to_lowercase());
            }
            // Best first in each account already, and the sort keeps that.
            View::Search(text) => {
                let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
                found.sort_by_key(|(_, item)| crate::search::fits(&item.name, &words));
            }
        }
        Ok(together)
    }

    /// How many names are read so far in all accounts, while a view waits until
    /// all of them are.
    #[must_use]
    pub fn names_read(&self) -> Option<usize> {
        let slots = self.slots();
        let counts = slots.values().filter_map(|slot| {
            // One that is still opening has read none.
            let slot = slot.try_lock().ok()?;
            slot.files.as_ref()?.names_read()
        });
        counts.reduce(|a, b| a + b)
    }

    /// The invitations to all accounts.
    pub async fn invitations(&self) -> Result<Together<Invitation>, Problem> {
        self.ask(Whom::All, |files| async move { files.invitations().await })
            .await
    }

    /// The links that all accounts saved.
    pub async fn saved_links(&self) -> Result<Together<SavedLink>, Problem> {
        self.ask(Whom::All, |files| async move { files.saved_links().await })
            .await
    }
}
