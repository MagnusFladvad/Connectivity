//! Every account's files together. When one account fails, the others go on.

use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;

use accounts_client::{AccountId, AccountInfo, Accounts, App};

use crate::services::{self, Drives};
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

/// What several accounts answered.
pub type Together<T> = app_core::Together<T, Problem>;

/// The files of every account Drive may use. What every app does with its
/// accounts is in [`app_core::Hub`].
pub struct Hub(app_core::Hub<Drives>);

impl Deref for Hub {
    type Target = app_core::Hub<Drives>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Hub {
    /// Uses the accounts in Connectivity, and starts its service if need be.
    pub async fn connect() -> Result<Self, Problem> {
        let folder = app_core::files::data_folder("drive");
        let drives = Drives::new(folder.clone());
        Ok(Self(
            app_core::Hub::connect(App::Drive, folder, drives).await?,
        ))
    }

    /// Uses these accounts, and keeps the app's own files in `folder`.
    #[must_use]
    pub fn new(accounts: Accounts, folder: PathBuf) -> Self {
        let drives = Drives::new(folder.clone());
        Self(app_core::Hub::new(App::Drive, accounts, folder, drives))
    }

    /// An account's files.
    pub async fn files(&self, account: &AccountId) -> Result<Arc<dyn DriveService>, Problem> {
        self.service(account).await
    }

    /// The page of an item at its service. Nothing is opened for it.
    #[must_use]
    pub fn web_page(&self, account: &AccountId, item: &Item) -> Option<String> {
        let mut opened = self.opened().into_iter();
        let (_, files) = opened.find(|(id, _)| id == account)?;
        files.web_page(item)
    }

    /// Forgets what belongs to accounts that are no longer in this list, on
    /// this computer.
    pub fn forget_gone(&self, listed: &[AccountInfo]) {
        self.0.forget_gone(listed);
        for entry in std::fs::read_dir(self.folder())
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            let gone = services::index_of(&name.to_string_lossy())
                .is_some_and(|id| !listed.iter().any(|account| account.id.0 == id));
            if gone && let Err(error) = std::fs::remove_file(entry.path()) {
                tracing::warn!(%error, "can't delete what search knew of an account");
            }
        }
    }

    /// Asks several accounts the same, all at once. Each answer comes with its
    /// account.
    async fn ask_each<T, F>(
        &self,
        whom: impl Fn(&AccountInfo) -> bool,
        question: impl Fn(Arc<dyn DriveService>) -> F,
    ) -> Result<Together<(AccountInfo, T)>, Problem>
    where
        F: Future<Output = Result<Vec<T>, Problem>>,
    {
        let question = &question;
        self.ask(whom, |account, files| async move {
            let found = question(files).await?.into_iter();
            let found: Vec<_> = found.map(|one| (account.clone(), one)).collect();
            Ok(found.into())
        })
        .await
    }

    /// A view of all accounts together.
    pub async fn view(&self, view: &View) -> Result<Together<(AccountInfo, Item)>, Problem> {
        // The trash and what is shared have no other place in the app.
        let only_combined = matches!(view, View::Recent | View::Search(_));
        let whom = |account: &AccountInfo| !only_combined || account.in_combined;
        let mut together = self
            .ask_each(whom, |files| async move {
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
        let opened = self.opened();
        let counts = opened.iter().filter_map(|(_, files)| files.names_read());
        counts.reduce(|a, b| a + b)
    }

    /// The invitations to all accounts.
    pub async fn invitations(&self) -> Result<Together<(AccountInfo, Invitation)>, Problem> {
        self.ask_each(|_| true, |files| async move { files.invitations().await })
            .await
    }

    /// The links that all accounts saved.
    pub async fn saved_links(&self) -> Result<Together<(AccountInfo, SavedLink)>, Problem> {
        self.ask_each(|_| true, |files| async move { files.saved_links().await })
            .await
    }
}
