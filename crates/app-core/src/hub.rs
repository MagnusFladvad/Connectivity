//! Every account an app may use, together. When one fails, the others go on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Instant;

use accounts_client::{AccountId, AccountInfo, Accounts, App};
use async_trait::async_trait;
use futures_util::future::join_all;
use tokio::sync::Mutex;

use crate::Problem;

/// How an app opens an account at its service.
#[async_trait]
pub trait Open: Send + Sync {
    /// What the app needs from a service, such as `dyn CalendarService`.
    type Service: ?Sized + Send + Sync;
    /// What can go wrong in the app.
    type Problem: Clone + From<Problem> + Send + Sync;

    /// Opens it. Called once for each account.
    async fn open(
        &self,
        accounts: &Accounts,
        account: &AccountInfo,
    ) -> Result<Arc<Self::Service>, Self::Problem>;
}

/// What several accounts answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Together<T, P> {
    /// What they found.
    pub found: Vec<T>,
    /// What couldn't answer, by name, and why.
    pub failed: Vec<(String, P)>,
}

impl<T, P> Default for Together<T, P> {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl<T, P> From<Vec<T>> for Together<T, P> {
    fn from(found: Vec<T>) -> Self {
        Self {
            found,
            failed: Vec::new(),
        }
    }
}

/// The accounts an app may use, each opened when it is first needed.
pub struct Hub<O: Open> {
    app: App,
    accounts: Accounts,
    folder: PathBuf,
    opener: O,
    slots: std::sync::Mutex<HashMap<AccountId, Arc<Mutex<Slot<O>>>>>,
}

/// An account, opened once. Each has its own slot, so that a slow one doesn't
/// hold up the others.
struct Slot<O: Open> {
    service: Option<Arc<O::Service>>,
    /// When opening failed last, and why.
    failed: Option<(Instant, O::Problem)>,
}

impl<O: Open> Hub<O> {
    /// Uses the accounts in Connectivity, and starts its service if need be.
    pub async fn connect(app: App, folder: PathBuf, opener: O) -> Result<Self, O::Problem> {
        let accounts = Accounts::connect(app).await.map_err(Problem::from)?;
        Ok(Self::new(app, accounts, folder, opener))
    }

    /// Uses these accounts, and keeps the app's own files in `folder`.
    #[must_use]
    pub fn new(app: App, accounts: Accounts, folder: PathBuf, opener: O) -> Self {
        Self {
            app,
            accounts,
            folder,
            opener,
            slots: std::sync::Mutex::default(),
        }
    }

    /// The way to Connectivity.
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
    pub async fn accounts(&self) -> Result<Vec<AccountInfo>, O::Problem> {
        let listed = self.accounts.list().await;
        Ok(listed.map_err(Problem::from)?)
    }

    /// The account for something new if none is named: the first in the user's
    /// order that is signed in for this app.
    pub async fn first_account(&self) -> Result<AccountInfo, O::Problem> {
        let mut listed = self.accounts().await?;
        if listed.is_empty() {
            let app = self.app.name();
            return Err(Problem::Account(format!(
                "There is no account yet. Add one in Connectivity, or let {app} use one there."
            ))
            .into());
        }
        let first = listed.iter().position(|a| a.is_signed_in_for(self.app));
        Ok(listed.swap_remove(first.unwrap_or(0)))
    }

    /// The account with this name, address or ID ([`find_account`]).
    pub async fn find_account(&self, given: &str) -> Result<AccountInfo, O::Problem> {
        Ok(find_account(self.accounts().await?, given)?)
    }

    /// An account at its service.
    pub async fn service(&self, account: &AccountId) -> Result<Arc<O::Service>, O::Problem> {
        let asked = Instant::now();
        let slot = Arc::clone(self.slots().entry(account.clone()).or_insert_with(|| {
            Arc::new(Mutex::new(Slot {
                service: None,
                failed: None,
            }))
        }));
        // Held while opening, so that two views don't open it twice.
        let mut slot = slot.lock().await;
        if let Some(service) = &slot.service {
            return Ok(Arc::clone(service));
        }
        // Whoever waited for an attempt that failed gets its answer.
        if let Some((when, problem)) = &slot.failed
            && *when >= asked
        {
            return Err(problem.clone());
        }
        let opened = match self.find_account(&account.0).await {
            Ok(account) => self.opener.open(&self.accounts, &account).await,
            Err(problem) => Err(problem),
        };
        match opened {
            Ok(service) => {
                slot.service = Some(Arc::clone(&service));
                Ok(service)
            }
            Err(problem) => {
                slot.failed = Some((Instant::now(), problem.clone()));
                Err(problem)
            }
        }
    }

    /// The accounts that are open now. Opens none, and waits for none.
    #[must_use]
    pub fn opened(&self) -> Vec<(AccountId, Arc<O::Service>)> {
        let slots = self.slots();
        let open = slots.iter().filter_map(|(id, slot)| {
            // One that is being opened isn't yet.
            let service = slot.try_lock().ok()?.service.clone()?;
            Some((id.clone(), service))
        });
        open.collect()
    }

    /// Uses this for an account, instead of opening it. For tests.
    pub fn put(&self, account: &AccountId, service: Arc<O::Service>) {
        let slot = Slot {
            service: Some(service),
            failed: None,
        };
        self.slots()
            .insert(account.clone(), Arc::new(Mutex::new(slot)));
    }

    /// Forgets accounts that are gone from Connectivity.
    pub fn forget_gone(&self, listed: &[AccountInfo]) {
        self.slots()
            .retain(|id, _| listed.iter().any(|account| account.id == *id));
    }

    /// Asks accounts the same, all at once: those for which `whom` is true.
    pub async fn ask<T, F>(
        &self,
        whom: impl Fn(&AccountInfo) -> bool,
        question: impl Fn(AccountInfo, Arc<O::Service>) -> F,
    ) -> Result<Together<T, O::Problem>, O::Problem>
    where
        F: Future<Output = Result<Together<T, O::Problem>, O::Problem>>,
    {
        let mut accounts = self.accounts().await?;
        accounts.retain(whom);
        let asked = accounts.into_iter().map(|account| {
            let question = &question;
            async move {
                let name = account.title();
                let answer = match self.service(&account.id).await {
                    Ok(service) => question(account, service).await,
                    Err(problem) => Err(problem),
                };
                (name, answer)
            }
        });
        let mut together = Together::default();
        for (name, answer) in join_all(asked).await {
            match answer {
                Ok(answer) => {
                    together.found.extend(answer.found);
                    together.failed.extend(answer.failed);
                }
                Err(problem) => together.failed.push((name, problem)),
            }
        }
        Ok(together)
    }

    fn slots(&self) -> MutexGuard<'_, HashMap<AccountId, Arc<Mutex<Slot<O>>>>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The account with this name, address or ID. Two services can have the same
/// address, so its service may be after it: "ada@example.org (Proton)".
pub fn find_account(listed: Vec<AccountInfo>, given: &str) -> Result<AccountInfo, Problem> {
    if let Some(exact) = listed.iter().find(|a| a.id.0 == given) {
        return Ok(exact.clone());
    }
    let with_service = |a: &AccountInfo| format!("{} ({})", a.email, a.service.name());
    let wanted = given.trim().to_lowercase();
    let mut fitting = listed;
    fitting.retain(|a| {
        [&a.name, &a.email, &a.title(), &with_service(a)]
            .into_iter()
            .any(|one| one.to_lowercase() == wanted)
    });
    match fitting.len() {
        0 => Err(Problem::Account(format!("There is no account {given}."))),
        1 => Ok(fitting.swap_remove(0)),
        _ => {
            let titles: Vec<String> = fitting.iter().map(with_service).collect();
            Err(Problem::Account(format!(
                "Several accounts are called {given}. Use one of these: {}.",
                titles.join(", ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use account_guard::State;
    use accounts_client::{Profile, Service, Way};

    use super::*;

    fn account(name: &str) -> AccountInfo {
        AccountInfo {
            id: AccountId(format!("id-{name}")),
            service: Service::Proton,
            name: name.to_owned(),
            email: format!("{name}@example.org"),
            profile: Profile::default(),
            signed_in_at: 0,
            state: State::Active,
            waiting_until: None,
            in_combined: true,
            ways: Way::ALL.to_vec(),
            apps: Vec::new(),
            default_for: [],
            notify: true,
        }
    }

    #[test]
    fn accounts_are_found_by_name_address_and_service() {
        let mut named = account("ada");
        named.name = "Work".to_owned();
        let other = account("bob");
        let find = |given: &str| find_account(vec![named.clone(), other.clone()], given);
        for given in [
            "id-ada",
            "work",
            "Ada@example.org",
            "Work (Proton)",
            "ada@example.org (proton)",
        ] {
            assert_eq!(find(given).expect("is found").id, named.id, "{given}");
        }
        assert!(find("carl").is_err());

        let mut same = other.clone();
        same.name = named.name.clone();
        let problem = find_account(vec![named.clone(), same], "Work").expect_err("two fit");
        assert_eq!(
            problem.to_string(),
            "Several accounts are called Work. Use one of these: \
             ada@example.org (Proton), bob@example.org (Proton)."
        );
    }
}
