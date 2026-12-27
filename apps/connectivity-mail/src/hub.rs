//! Every account's mail together. When one account fails, the others go on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Instant;

use accounts_client::{AccountId, AccountInfo, Accounts, App};
use futures_util::future::join_all;
use tokio::sync::Mutex;

use crate::services::{self, Extra};
use crate::{Listed, Mail, MailId, MailService, Newsletter, Problem, Query, Where};

/// How the app writes a mail outside its window: `id:`, the account, a slash
/// and the mail.
const WRITTEN: &str = "id:";

/// What several accounts answered.
#[derive(Clone, Debug)]
pub struct Together<T> {
    /// What each found, with its account.
    pub found: Vec<(AccountInfo, T)>,
    /// The accounts that couldn't answer, and why.
    pub failed: Vec<(AccountInfo, Problem)>,
}

/// Mails of several accounts.
#[derive(Clone, Debug)]
pub struct Mails {
    /// The mails, sorted, with their accounts.
    pub found: Vec<(AccountInfo, Mail)>,
    /// The accounts that couldn't answer, and why.
    pub failed: Vec<(AccountInfo, Problem)>,
    /// How many there are in all.
    pub total: usize,
    /// Whether there are more pages.
    pub more: bool,
}

/// The mail of every account that Mail may use.
pub struct Hub {
    accounts: Accounts,
    folder: PathBuf,
    open: std::sync::Mutex<HashMap<AccountId, Arc<Mutex<Slot>>>>,
}

/// An account's mail, opened once. Each account has its own, so that a slow
/// one doesn't hold up the others.
#[derive(Default)]
struct Slot {
    mail: Option<Arc<dyn MailService>>,
    /// When opening failed last, and why.
    failed: Option<(Instant, Problem)>,
}

/// Writes a mail for the command line and assistants.
#[must_use]
pub fn written(account: &AccountId, mail: &MailId) -> String {
    format!("{WRITTEN}{account}/{mail}")
}

impl Hub {
    /// Uses the accounts in Connectivity, and starts its service if need be.
    pub async fn connect() -> Result<Self, Problem> {
        let accounts = Accounts::connect(App::Mail).await?;
        Ok(Self::new(accounts, crate::data_folder()))
    }

    /// Uses these accounts, and keeps the app's own files in `folder`.
    #[must_use]
    pub fn new(accounts: Accounts, folder: PathBuf) -> Self {
        Self {
            accounts,
            folder,
            open: std::sync::Mutex::default(),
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

    /// The account for new things: the default one, else the first.
    pub async fn default_account(&self) -> Result<AccountInfo, Problem> {
        let mut listed = self.accounts().await?;
        let default = listed.iter().position(|a| a.is_default(App::Mail));
        if listed.is_empty() {
            return Err(Problem::Account(
                "Mail has no account yet. Add one in Connectivity, or let Mail use one there."
                    .to_owned(),
            ));
        }
        Ok(listed.swap_remove(default.unwrap_or(0)))
    }

    /// The account with this name, title, address or ID; the default one
    /// without.
    pub async fn find_account(&self, given: Option<&str>) -> Result<AccountInfo, Problem> {
        let Some(given) = given else {
            return self.default_account().await;
        };
        let listed = self.accounts().await?;
        if let Some(exact) = listed.iter().find(|a| a.id.0 == given) {
            return Ok(exact.clone());
        }
        let mut fitting = listed.into_iter().filter(|a| {
            let same = |name: &str| name.to_lowercase() == given.to_lowercase();
            same(&a.name) || same(&a.title()) || same(&a.email)
        });
        match (fitting.next(), fitting.next()) {
            (Some(account), None) => Ok(account),
            // The same address can be at several services.
            (Some(one), Some(other)) => Err(Problem::Account(format!(
                "Several accounts are called {given}. Say which: {} or {}.",
                one.title(),
                other.title()
            ))),
            (None, _) => Err(Problem::Account(format!("There is no account {given}."))),
        }
    }

    /// The account and the mail that [`written`] wrote.
    pub async fn find_mail(&self, given: &str) -> Result<(AccountInfo, MailId), Problem> {
        let parts = given.strip_prefix(WRITTEN).unwrap_or(given).split_once('/');
        let (account, mail) = parts.ok_or_else(|| {
            Problem::Other(format!("{given} is no mail. Use an id from a listing."))
        })?;
        let account = self.find_account(Some(account)).await?;
        Ok((account, MailId(mail.to_owned())))
    }

    /// An account's mail.
    pub async fn mail(&self, account: &AccountId) -> Result<Arc<dyn MailService>, Problem> {
        let asked = Instant::now();
        let slot = Arc::clone(self.slots().entry(account.clone()).or_default());
        // Held while opening, so that two views don't open it twice.
        let mut slot = slot.lock().await;
        if let Some(mail) = &slot.mail {
            return Ok(Arc::clone(mail));
        }
        // Whoever waited for an attempt that failed gets its answer.
        if let Some((when, problem)) = &slot.failed
            && *when >= asked
        {
            return Err(problem.clone());
        }
        let opened = async {
            let info = self.find_account(Some(&account.0)).await?;
            services::open(&self.accounts, &info).await
        };
        match opened.await {
            Ok(mail) => {
                slot.mail = Some(Arc::clone(&mail));
                Ok(mail)
            }
            Err(problem) => {
                slot.failed = Some((Instant::now(), problem.clone()));
                Err(problem)
            }
        }
    }

    fn slots(&self) -> MutexGuard<'_, HashMap<AccountId, Arc<Mutex<Slot>>>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The mail's page at its service. Nothing is opened for it.
    #[must_use]
    pub fn web_page(&self, account: &AccountId, mail: &Mail) -> Option<String> {
        let slot = Arc::clone(self.slots().get(account)?);
        // Taken only while the account is opened for the first time.
        let slot = slot.try_lock().ok()?;
        Some(slot.mail.as_ref()?.web_page(mail))
    }

    /// Forgets accounts that are gone from Accounts.
    pub async fn forget_gone(&self) -> Result<(), Problem> {
        let listed = self.accounts().await?;
        self.slots()
            .retain(|id, _| listed.iter().any(|a| a.id == *id));
        Ok(())
    }

    /// Asks the accounts in combined views the same, all at once.
    pub(crate) async fn ask<T, F>(
        &self,
        question: impl Fn(AccountInfo, Arc<dyn MailService>) -> F,
    ) -> Result<Together<T>, Problem>
    where
        F: Future<Output = Result<T, Problem>>,
    {
        self.ask_those(|_| true, question).await
    }

    /// Asks only those accounts in combined views that `fit`.
    async fn ask_those<T, F>(
        &self,
        fit: impl Fn(&AccountInfo) -> bool,
        question: impl Fn(AccountInfo, Arc<dyn MailService>) -> F,
    ) -> Result<Together<T>, Problem>
    where
        F: Future<Output = Result<T, Problem>>,
    {
        let mut accounts = self.accounts().await?;
        accounts.retain(|account| account.in_combined && fit(account));
        let asked = accounts.into_iter().map(|account| {
            let question = &question;
            async move {
                let answer = match self.mail(&account.id).await {
                    Ok(mail) => question(account.clone(), mail).await,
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
                Ok(found) => together.found.push((account, found)),
                Err(problem) => together.failed.push((account, problem)),
            }
        }
        Ok(together)
    }

    /// The first `pages` pages of mails, of one account or of all together.
    /// Each has its own folders, so a folder goes with one account.
    pub async fn list(
        &self,
        account: Option<&AccountInfo>,
        query: &Query,
        pages: usize,
    ) -> Result<Mails, Problem> {
        let read = |mail: Arc<dyn MailService>| async move {
            let asked = (0..pages.max(1)).map(|page| {
                let query = Query {
                    page,
                    ..query.clone()
                };
                let mail = Arc::clone(&mail);
                async move { mail.list(&query).await }
            });
            // The first page says how many there are, but asking for a page
            // that isn't there costs nothing more.
            let mut all = Listed::default();
            for listed in join_all(asked).await {
                let listed = listed?;
                all.total = listed.total;
                all.page_size = listed.page_size;
                for mail in listed.mails {
                    // Pages move when mail comes in between two answers.
                    if !all.mails.iter().any(|known| known.id == mail.id) {
                        all.mails.push(mail);
                    }
                }
            }
            Ok(all)
        };
        let together = match (account, &query.place) {
            (Some(account), _) => Together {
                found: vec![(account.clone(), read(self.mail(&account.id).await?).await?)],
                failed: Vec::new(),
            },
            (None, Where::Folder(_)) => {
                return Err(Problem::Account(
                    "Say which account the folder is in.".to_owned(),
                ));
            }
            (None, Where::Role(_)) => self.ask(|_, mail| read(mail)).await?,
        };
        Ok(merged(together, pages.max(1), query.oldest_first))
    }

    /// The newsletters of all accounts whose service lists them.
    pub async fn newsletters(&self) -> Result<Together<Vec<Newsletter>>, Problem> {
        let fit =
            |account: &AccountInfo| services::has(account.service, Extra::Newsletters).shown();
        self.ask_those(fit, |_, mail| async move { mail.newsletters().await })
            .await
    }

    /// Whether anything changed in any account since the last time. Accounts
    /// that can't answer count as unchanged: what is shown tells about them.
    pub async fn changed(&self) -> Result<bool, Problem> {
        let answers = self
            .ask(|_, mail| async move { mail.changed().await })
            .await?;
        Ok(answers.found.iter().any(|(_, changed)| *changed))
    }
}

/// One list of the mails of several accounts. It ends where one of them has
/// mails that weren't read yet: what comes after could be in the wrong place.
fn merged(together: Together<Listed>, pages: usize, oldest_first: bool) -> Mails {
    let order = |mail: &Mail| if oldest_first { mail.time } else { -mail.time };
    let (mut found, mut total, mut end) = (Vec::new(), 0, None::<i64>);
    for (account, listed) in together.found {
        total += listed.total;
        if listed.total > pages * listed.page_size
            && let Some(last) = listed.mails.last()
        {
            let last = order(last);
            end = Some(end.map_or(last, |end| end.min(last)));
        }
        let mails = listed.mails.into_iter();
        found.extend(mails.map(|mail| (account.clone(), mail)));
    }
    if let Some(end) = end {
        found.retain(|(_, mail)| order(mail) <= end);
    }
    found.sort_by_key(|(_, mail)| order(mail));
    Mails {
        found,
        failed: together.failed,
        total,
        more: end.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::account;

    fn listed(times: &[i64], total: usize) -> Listed {
        let mail = |time: &i64| Mail {
            id: MailId(time.to_string()),
            time: *time,
            ..Mail::default()
        };
        Listed {
            mails: times.iter().map(mail).collect(),
            total,
            page_size: 3,
        }
    }

    #[test]
    fn mails_of_several_accounts_are_in_one_order() {
        let together = Together {
            found: vec![
                (account("busy"), listed(&[9, 8, 7], 10)),
                (account("quiet"), listed(&[8, 2], 2)),
            ],
            failed: vec![(account("gone"), Problem::Gone)],
        };
        let mails = merged(together, 1, false);
        let times: Vec<i64> = mails.found.iter().map(|(_, mail)| mail.time).collect();
        // The 2 waits: the busy account may have mails before it.
        assert_eq!(times, [9, 8, 8, 7]);
        assert!(mails.more);
        assert_eq!((mails.total, mails.failed.len()), (12, 1));
    }

    #[test]
    fn the_last_page_shows_everything() {
        let together = Together {
            found: vec![
                (account("a"), listed(&[1, 5], 2)),
                (account("b"), listed(&[2, 3, 4], 3)),
            ],
            failed: Vec::new(),
        };
        let mails = merged(together, 1, true);
        let times: Vec<i64> = mails.found.iter().map(|(_, mail)| mail.time).collect();
        assert_eq!(times, [1, 2, 3, 4, 5]);
        assert!(!mails.more);
    }
}
