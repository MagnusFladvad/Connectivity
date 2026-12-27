//! Accounts as folders on this computer, for the file manager and every other
//! program. What is in them can be read, and files and folders can be added.
//! Nothing of them is saved on disk.
//!
//! One program in the background, `connectivity-drive folders`, shows the
//! accounts that the user chose. It runs only while there are any.

mod choice;
mod fuse;
mod incoming;
mod readers;
mod reveal;
mod tree;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use accounts_client::{AccountId, AccountInfo};
use tokio::signal::unix::{SignalKind, signal};

use self::choice::Alone;
pub use self::choice::Folders;
pub(crate) use self::fuse::KIND;
use self::fuse::Session;
pub(crate) use self::readers::saves_copies;
pub(crate) use self::reveal::{open_folder, select};
use self::tree::Tree;
use crate::{Hub, Problem};

/// How long to wait before asking for the accounts again.
const AGAIN: Duration = Duration::from_secs(3);

/// The folder's name: the service, and the account's address there.
fn name(account: &AccountInfo) -> String {
    let name = format!("{} ({})", account.service.name(), account.email);
    crate::files::local_name(&name)
}

/// The accounts that are shown now.
struct Shown {
    /// The folder they are in.
    under: PathBuf,
    /// Each with its name.
    now: HashMap<AccountId, (String, Session)>,
}

impl Shown {
    /// Shows exactly the accounts that are chosen.
    fn update(&mut self, hub: &Arc<Hub>, chosen: &[AccountId], accounts: &[AccountInfo]) {
        let wanted: Vec<(&AccountId, String)> = accounts
            .iter()
            .filter(|account| chosen.contains(&account.id))
            .map(|account| (&account.id, name(account)))
            .collect();
        let gone: Vec<AccountId> = self
            .now
            .iter()
            .filter(|(id, (name, session))| {
                session.has_ended()
                    || !wanted
                        .iter()
                        .any(|(wanted, now)| wanted == id && now == name)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.hide(&id);
        }
        for (id, name) in wanted {
            if self.now.contains_key(id) {
                continue;
            }
            let at = self.under.join(&name);
            let tree = Tree::new(Arc::clone(hub), id.clone());
            let shown = std::fs::create_dir_all(&at)
                .and_then(|()| fuse::show(tree, &at, hub.folder().join("adding")));
            match shown {
                Ok(session) => drop(self.now.insert(id.clone(), (name, session))),
                Err(error) => tracing::error!(%error, "can't show an account as a folder"),
            }
        }
    }

    fn hide(&mut self, id: &AccountId) {
        if let Some((name, session)) = self.now.remove(id) {
            drop(session);
            let _ = std::fs::remove_dir(self.under.join(name));
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let all: Vec<AccountId> = self.now.keys().cloned().collect();
        for id in all {
            self.hide(&id);
        }
    }
}

/// Removes what a crash left behind.
fn clean(under: &Path) {
    for left in std::fs::read_dir(under).into_iter().flatten().flatten() {
        let _ = std::process::Command::new("fusermount3")
            .args(["-u", "-z", "-q", "--"])
            .arg(left.path())
            .status();
        let _ = std::fs::remove_dir(left.path());
    }
}

/// Shows the chosen accounts until none is left, or until it is told to end.
/// Does nothing if another one runs already.
pub async fn serve(hub: Arc<Hub>, folders: &Folders) -> Result<(), Problem> {
    // Before anyone can know this one and send it a signal.
    let mut changed = signal(SignalKind::hangup())?;
    let mut end = signal(SignalKind::terminate())?;
    let mut stop = signal(SignalKind::interrupt())?;
    let Some(_alone) = Alone::new(folders)? else {
        return Ok(());
    };
    clean(folders.under());
    let mut shown = Shown {
        under: folders.under().to_owned(),
        now: HashMap::new(),
    };
    let mut accounts: Option<Vec<AccountInfo>> = None;
    loop {
        let mut watcher = None;
        loop {
            let chosen = folders.chosen();
            if chosen.is_empty() {
                return Ok(());
            }
            if let Some(accounts) = &accounts {
                shown.update(&hub, &chosen, accounts);
            }
            let next = async {
                if watcher.is_none() {
                    watcher = Some(hub.accounts_client().watch().await?);
                }
                match &mut watcher {
                    Some(watcher) => watcher.next().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                listed = next => match listed {
                    Ok(listed) => accounts = Some(listed),
                    Err(failure) => {
                        tracing::warn!(%failure, "can't follow the accounts");
                        break;
                    }
                },
                _ = changed.recv() => {}
                _ = end.recv() => return Ok(()),
                _ = stop.recv() => return Ok(()),
            }
        }
        tokio::select! {
            () = tokio::time::sleep(AGAIN) => {}
            _ = changed.recv() => {}
            _ = end.recv() => return Ok(()),
            _ = stop.recv() => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
