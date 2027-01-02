//! Items as the user or an assistant writes them.
//!
//! - `/Letters/a.txt`: in "My files" of the first account.
//! - `Work:/Letters/a.txt`: in the account with that name or address.
//! - `id:…`: any item, also in the trash, on a computer or shared by others.
//!   Listings have these.

use std::fmt::Write;
use std::sync::Arc;

use accounts_client::{AccountId, AccountInfo};

use crate::{DriveService, Hub, Item, ItemId, Problem};

/// An item, and the account it is in.
pub struct Place {
    /// The account.
    pub account: AccountInfo,
    /// Its files.
    pub files: Arc<dyn DriveService>,
    /// The item.
    pub item: Item,
}

/// How an item is written so that it is found again wherever it is.
#[must_use]
pub fn written(account: &AccountId, item: &ItemId) -> String {
    format!("id:{account}/{item}")
}

impl Hub {
    /// The account a path starts with, else the default one, and the names.
    async fn start<'a>(&self, path: &'a str) -> Result<(AccountInfo, Vec<&'a str>), Problem> {
        let first = path.split('/').next().unwrap_or_default();
        let (account, rest) = match first.split_once(':') {
            Some((account, _)) => {
                let found = self.find_account(account).await.map_err(|problem| {
                    let mut text = problem.to_string();
                    let _ = write!(text, " For a name with a colon, start with /.");
                    Problem::from(app_core::Problem::Account(text))
                })?;
                (found, &path[account.len() + 1..])
            }
            None => (self.first_account().await?, path),
        };
        Ok((account, rest.split('/').filter(|n| !n.is_empty()).collect()))
    }

    async fn by_id(&self, id: &str) -> Result<Place, Problem> {
        let (account, item) = id.split_once('/').ok_or(Problem::GONE)?;
        let account = self.find_account(account).await?;
        let files = self.files(&account.id).await?;
        let item = files.item(&item.parse()?).await?;
        Ok(Place {
            account,
            files,
            item,
        })
    }

    async fn walk(&self, account: AccountInfo, names: &[&str]) -> Result<Place, Problem> {
        let files = self.files(&account.id).await?;
        let mut item = files.item(&files.top()).await?;
        for name in names {
            if !item.is_folder() {
                return Err(Problem::other(format!("{} is not a folder.", item.name)));
            }
            let inside = files.list(&item.id).await?;
            item = inside
                .into_iter()
                .find(|item| item.name == *name)
                .ok_or_else(|| Problem::other(format!("There is no {name} in {}.", item.name)))?;
        }
        Ok(Place {
            account,
            files,
            item,
        })
    }

    /// The item at a path, or with an ID.
    pub async fn place(&self, text: &str) -> Result<Place, Problem> {
        if let Some(id) = text.strip_prefix("id:") {
            return self.by_id(id).await;
        }
        let (account, names) = self.start(text).await?;
        self.walk(account, &names).await
    }

    /// The folder a new item goes in, and its name.
    pub async fn new_place<'a>(&self, path: &'a str) -> Result<(Place, &'a str), Problem> {
        let (account, mut names) = self.start(path).await?;
        let name = names.pop().ok_or(Problem::BadName)?;
        Ok((self.walk(account, &names).await?, name))
    }

    /// An item in the trash, by ID or by name.
    pub async fn trashed_place(&self, text: &str) -> Result<Place, Problem> {
        if let Some(id) = text.strip_prefix("id:") {
            let place = self.by_id(id).await?;
            return if place.item.deleted.is_some() {
                Ok(place)
            } else {
                Err(Problem::other(format!(
                    "{} is not in the trash.",
                    place.item.name
                )))
            };
        }
        let (account, names) = self.start(text).await?;
        let files = self.files(&account.id).await?;
        let wanted = names.join("/");
        let trashed = files.trashed().await?.into_iter();
        let mut fitting = trashed.filter(|item| item.name == wanted);
        match (fitting.next(), fitting.next()) {
            (Some(item), None) => Ok(Place {
                account,
                files,
                item,
            }),
            (None, _) => Err(Problem::other(format!(
                "There is no {wanted} in the trash."
            ))),
            _ => Err(Problem::other(format!(
                "Several items in the trash are called {wanted}. Use the ID."
            ))),
        }
    }
}
