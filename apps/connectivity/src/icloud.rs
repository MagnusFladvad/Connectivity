//! Accounts made of a login that the user's browser has: iCloud's. What the
//! service does with them; the calls themselves are `icloud-auth`'s.

use std::fmt;
use std::sync::Arc;

use account_guard::{Gate, Refusal, Saved};
use accounts_client::{AccountId, BrowserLogin, Failure, LoginState, Profile, Service, Way};
use async_trait::async_trait;
use browser_login::Cookie;
use browser_login::Login;
use icloud_auth::{Check, Client, Error};

use crate::hub::{Hub, lock, new_id, now, storage};
use crate::registry::Record;
use crate::secrets::Secret;

/// What iCloud says about an account.
pub(crate) struct Signed {
    /// iCloud's own number for it.
    pub user: String,
    pub address: Option<String>,
    pub name: Option<String>,
    /// Storage, in bytes; 0 where iCloud didn't say.
    pub used: u64,
    pub total: u64,
}

/// What a check of a login found.
pub(crate) enum Looked {
    Works(Signed),
    WebAccessOff(Signed),
    Ended,
}

/// The browsers of this computer, and iCloud. A test puts its own here: it
/// must not read the real ones.
#[async_trait]
pub(crate) trait Browsers: fmt::Debug + Send + Sync {
    /// The logins to iCloud that browsers have.
    async fn logins(&self) -> Vec<Login>;
    /// Asks iCloud whether a login works, through `gate`.
    async fn check(&self, cookies: &[Cookie], gate: Arc<dyn Gate>) -> Result<Looked, Error>;
}

/// The real ones.
#[derive(Debug)]
pub(crate) struct ThisComputer;

#[async_trait]
impl Browsers for ThisComputer {
    async fn logins(&self) -> Vec<Login> {
        browser_login::find(icloud_auth::wanted()).await.logins
    }

    async fn check(&self, cookies: &[Cookie], gate: Arc<dyn Gate>) -> Result<Looked, Error> {
        let client = Client::new(gate)?;
        let (mut account, web_access) = match client.check(cookies).await? {
            Check::SignedIn(account) => (account, true),
            Check::WebAccessOff(account) => (account, false),
            Check::LoginEnded => return Ok(Looked::Ended),
        };
        // Only to show: an account works without it.
        let space = if web_access {
            client.storage(&mut account).await.unwrap_or_default()
        } else {
            icloud_auth::Storage::default()
        };
        let signed = Signed {
            user: account.id.clone(),
            address: account.address.clone(),
            name: account.name.clone(),
            used: space.used.unwrap_or_default(),
            total: space.total.unwrap_or_default(),
        };
        Ok(if web_access {
            Looked::Works(signed)
        } else {
            Looked::WebAccessOff(signed)
        })
    }
}

/// A login that was shown to the user, until the next look.
pub(crate) struct Shown {
    cookies: Vec<Cookie>,
    signed: Signed,
}

fn failed(error: Error) -> Failure {
    match error {
        Error::Refused(refusal) => Failure::Stopped(refusal),
        other => Failure::Service(other.to_string()),
    }
}

impl Hub {
    /// The logins that browsers have, each checked with one look.
    pub(crate) async fn browser_logins(
        &self,
        service: Service,
    ) -> Result<Vec<BrowserLogin>, Failure> {
        if !service.ways().contains(&Way::Browser) {
            return Ok(Vec::new());
        }
        lock(&self.shown).clear();
        let mut listed = Vec::new();
        for login in self.browsers.logins().await {
            let gate = self.sign_in_gate(service);
            // Any other error stops the looking: no call is tried again.
            let looked = match self.browsers.check(&login.cookies, gate).await {
                Ok(looked) => looked,
                Err(Error::LoginEnded) => Looked::Ended,
                Err(error) => return Err(failed(error)),
            };
            let (state, signed) = match looked {
                Looked::Works(signed) => (LoginState::Works, Some(signed)),
                Looked::WebAccessOff(signed) => (LoginState::WebAccessOff, Some(signed)),
                Looked::Ended => (LoginState::Ended, None),
            };
            let id = new_id();
            listed.push(BrowserLogin {
                id: id.clone(),
                browser: login.browser.name().to_owned(),
                profile: login.profile,
                address: signed.as_ref().and_then(|signed| signed.address.clone()),
                state,
                added: signed
                    .as_ref()
                    .is_some_and(|signed| self.known(service, &signed.user).is_some()),
            });
            if let (LoginState::Works, Some(signed)) = (state, signed) {
                let cookies = login.cookies;
                lock(&self.shown).insert(id, Shown { cookies, signed });
            }
        }
        Ok(listed)
    }

    fn known(&self, service: Service, user: &str) -> Option<AccountId> {
        lock(&self.registry)
            .accounts
            .iter()
            .find(|record| record.service == service && record.user == user)
            .map(|record| record.id.clone())
    }

    /// Adds the accounts of these logins, or renews their login.
    pub(crate) async fn import_logins(&self, ids: &[String]) -> Result<Vec<AccountId>, Failure> {
        let mut added = Vec::new();
        for id in ids {
            let shown = lock(&self.shown).remove(id).ok_or(Failure::Gone)?;
            added.push(self.import(shown).await?);
        }
        Ok(added)
    }

    async fn import(&self, shown: Shown) -> Result<AccountId, Failure> {
        let service = Service::ICloud;
        let Shown { cookies, signed } = shown;
        let secret = Secret::of_login(&cookies);
        let profile = Profile {
            display_name: signed.name.unwrap_or_default(),
            used_space: signed.used,
            max_space: signed.total,
        };
        if let Some(id) = self.known(service, &signed.user) {
            let live = self.live(&id)?;
            let saved = self.config.secrets.save(&id, &secret).await;
            saved.map_err(storage)?;
            self.edit(&id, |record| {
                record.profile = profile;
                record.signed_in_at = now();
            })?;
            live.keeper.signed_in();
            return Ok(id);
        }
        let id = AccountId(new_id());
        let saved = self.config.secrets.save(&id, &secret).await;
        saved.map_err(storage)?;
        let email = signed.address.unwrap_or_default();
        // One choice for all of them in the window.
        let notify = lock(&self.registry).accounts.iter().all(|one| one.notify);
        let record = Record {
            id: id.clone(),
            service,
            user: signed.user,
            name: if email.is_empty() {
                service.name().to_owned()
            } else {
                email.clone()
            },
            email,
            profile,
            ways: vec![Way::Browser],
            signed_in_at: now(),
            in_combined: true,
            apps: service.apps(Way::Browser).collect(),
            notify,
            guard: Saved::default(),
        };
        self.bring_up(&record);
        self.change(|registry| {
            registry.accounts.push(record);
            Ok(())
        })?;
        Ok(id)
    }

    /// Looks at an account's login again: one call, and its storage. Used to
    /// resume and to refresh.
    pub(crate) async fn look_again(&self, id: &AccountId) -> Result<(), Failure> {
        let secret = self.config.secrets.load(id).await.map_err(storage)?;
        let cookies = secret.map(|secret| secret.login()).unwrap_or_default();
        if cookies.is_empty() {
            return Err(Refusal::SignIn.into());
        }
        let gate = self.account_gate(id)?;
        let signed = match self.browsers.check(&cookies, gate).await {
            Ok(Looked::Works(signed) | Looked::WebAccessOff(signed)) => signed,
            Ok(Looked::Ended) => return Err(Refusal::SignIn.into()),
            Err(error) => return Err(failed(error)),
        };
        self.edit(id, |record| {
            record.profile.used_space = signed.used;
            record.profile.max_space = signed.total;
        })
    }

    /// Checks with one look whether a paused account works again.
    pub(crate) async fn resume_login(&self, id: &AccountId) -> Result<(), Failure> {
        let live = self.live(id)?;
        if live.keeper.begin_resume() {
            self.look_again(id).await?;
        }
        Ok(())
    }

    /// Forgets an account. The browser's login is the user's: nothing is ended
    /// at the service.
    pub(crate) async fn forget_login(&self, id: &AccountId) -> Result<bool, Failure> {
        self.forget(id).await?;
        Ok(true)
    }
}
