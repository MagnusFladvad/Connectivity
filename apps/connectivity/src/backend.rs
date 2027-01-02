//! What is behind the window: the way to the service, where the accounts are.

use accounts_client::{AccountInfo, Accounts, App};
use app_core::{Behind, Problem};

/// The app behind its window.
pub type Backend = app_core::Backend<Desk>;

/// The one place that may change the accounts.
pub struct Desk(Accounts);

impl Desk {
    /// Uses this service.
    #[must_use]
    pub fn new(accounts: Accounts) -> Self {
        Self(accounts)
    }
}

impl Behind for Desk {
    type Problem = Problem;

    async fn connect() -> Result<Self, Problem> {
        Ok(Self(Accounts::connect(App::Accounts).await?))
    }

    fn accounts_client(&self) -> &Accounts {
        &self.0
    }

    fn forget_gone(&self, _: &[AccountInfo]) {}

    /// The service tells of every change by itself.
    fn refresh(&self) -> impl Future<Output = Result<bool, Problem>> + Send {
        std::future::ready(Ok(false))
    }
}
