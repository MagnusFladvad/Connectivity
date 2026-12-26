//! The list of accounts, without secrets, in one file.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use account_guard::Saved;
use accounts_client::{AccountId, App, Profile, Service, Way};
use serde::{Deserialize, Serialize};

use crate::files;

/// One account, as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// Its ID here.
    pub id: AccountId,
    /// The service.
    pub service: Service,
    /// The service's own ID for the user: signing in to the same account
    /// again replaces the sign-in instead of adding the account twice.
    pub user: String,
    /// What the user calls it.
    pub name: String,
    /// Its address.
    pub email: String,
    /// Its profile, as last seen.
    pub profile: Profile,
    /// The ways it is signed in. Before there were two, all were on the
    /// service's page.
    #[serde(default = "on_the_service_page")]
    pub ways: Vec<Way>,
    /// When it was signed in to (Unix seconds).
    pub signed_in_at: u64,
    /// Whether it's in combined views.
    pub in_combined: bool,
    /// The apps that may use it.
    pub apps: Vec<App>,
    /// Whether the user is told when it stops.
    pub notify: bool,
    /// Its protection: a pause survives a restart.
    pub guard: Saved,
}

fn on_the_service_page() -> Vec<Way> {
    vec![Way::ServicePage]
}

/// The accounts in the user's order, and which one each app uses for new things.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    /// The accounts.
    #[serde(default)]
    pub accounts: Vec<Record>,
    /// The user's choices of default account.
    #[serde(default)]
    pub defaults: BTreeMap<App, AccountId>,
}

impl Registry {
    /// Where the list is, in the service's folder.
    #[must_use]
    pub fn path(folder: &Path) -> PathBuf {
        folder.join("accounts.json")
    }

    /// Reads the list. A damaged file is an error: starting with an empty list
    /// would overwrite it, and forget which accounts are paused.
    pub fn load(folder: &Path) -> io::Result<Self> {
        match files::read(&Self::path(folder))? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            None => Ok(Self::default()),
        }
    }

    /// Writes the list.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        files::write_private(&Self::path(folder), &bytes)
    }

    /// An account.
    #[must_use]
    pub fn get(&self, id: &AccountId) -> Option<&Record> {
        self.accounts.iter().find(|record| &record.id == id)
    }

    /// An account, to change.
    pub fn get_mut(&mut self, id: &AccountId) -> Option<&mut Record> {
        self.accounts.iter_mut().find(|record| &record.id == id)
    }

    /// The account an app uses for new things: the user's choice, else the
    /// first the app may use.
    #[must_use]
    pub fn default_for(&self, app: App) -> Option<&AccountId> {
        let may_use = |id: &&AccountId| self.get(id).is_some_and(|r| r.apps.contains(&app));
        self.defaults.get(&app).filter(may_use).or_else(|| {
            self.accounts
                .iter()
                .find(|record| record.apps.contains(&app))
                .map(|record| &record.id)
        })
    }
}
