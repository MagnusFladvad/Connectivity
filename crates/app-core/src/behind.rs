//! An app's hub, as its window needs it.

use std::fmt::Display;
use std::sync::Arc;

use accounts_client::{AccountInfo, Accounts};
use tokio::sync::OnceCell;

use crate::Problem;

/// What is behind an app's window: its hub.
pub trait Behind: Sized + Send + Sync + 'static {
    /// What can go wrong in the app, in words for the user.
    type Problem: Clone + Display + From<Problem> + Send + Sync + 'static;

    /// Uses the accounts in Connectivity, and starts its service if need be.
    fn connect() -> impl Future<Output = Result<Self, Self::Problem>> + Send;

    /// The way to Connectivity.
    fn accounts_client(&self) -> &Accounts;

    /// Lets go of what was opened for accounts that are no longer in this list.
    fn forget_gone(&self, accounts: &[AccountInfo]);

    /// Asks the services whether anything changed elsewhere.
    fn refresh(&self) -> impl Future<Output = Result<bool, Self::Problem>> + Send;
}

/// The app behind its windows. It connects when it is first needed.
pub struct Backend<H>(Arc<OnceCell<Arc<H>>>);

impl<H> Clone for Backend<H> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<H> Default for Backend<H> {
    fn default() -> Self {
        Self(Arc::new(OnceCell::new()))
    }
}

impl<H: Behind> Backend<H> {
    /// One that is connected already, for tests.
    #[must_use]
    pub fn with(hub: H) -> Self {
        Self(Arc::new(OnceCell::new_with(Some(Arc::new(hub)))))
    }

    /// Connects, the first time.
    pub async fn hub(&self) -> Result<Arc<H>, H::Problem> {
        let hub = self
            .0
            .get_or_try_init(async || H::connect().await.map(Arc::new));
        Ok(Arc::clone(hub.await?))
    }
}
