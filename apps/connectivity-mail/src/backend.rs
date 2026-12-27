//! What the window and the web page's own routes share.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use app_ui::files::local_name;
use tempfile::TempDir;
use tokio::sync::OnceCell;

use crate::{Hub, Problem, data_folder};

/// The accounts' mail, ready to use.
#[derive(Clone)]
pub struct Ready {
    /// The accounts' mail.
    pub hub: Arc<Hub>,
}

/// The app behind its pages. It connects when it is first needed.
#[derive(Clone, Default)]
pub struct Backend(Arc<Inner>);

#[derive(Default)]
struct Inner {
    ready: OnceCell<Ready>,
    /// Files that browsers have sent and that aren't in a draft yet.
    received: Mutex<HashMap<String, Arc<TempDir>>>,
}

const RECEIVED: &str = "received";
const OPENED: &str = "opened";

impl Backend {
    /// Connects to Accounts, the first time.
    pub async fn ready(&self) -> Result<Ready, Problem> {
        let ready = self.0.ready.get_or_try_init(async || {
            let hub = Arc::new(Hub::connect().await?);
            clean(hub.folder());
            Ok::<_, Problem>(Ready { hub })
        });
        Ok(ready.await?.clone())
    }

    fn folders(&self) -> MutexGuard<'_, HashMap<String, Arc<TempDir>>> {
        let received = self.0.received.lock();
        received.unwrap_or_else(PoisonError::into_inner)
    }

    /// A folder for files that a browser sends, by a name nobody can guess.
    pub fn receive(&self) -> Result<String, Problem> {
        let folder = temporary(&data_folder(), RECEIVED)?;
        let name = format!("{:032x}", rand::random::<u128>());
        self.folders().insert(name.clone(), Arc::new(folder));
        Ok(name)
    }

    /// The folder of [`Self::receive`].
    #[must_use]
    pub fn received(&self, name: &str) -> Option<Arc<TempDir>> {
        self.folders().get(name).cloned()
    }

    /// Forgets such a folder. It is deleted when nobody uses it any more.
    pub fn forget(&self, name: &str) {
        self.folders().remove(name);
    }
}

/// Deletes what earlier runs left behind. What is less than a day old may be
/// in use by another window or by the program that opened it.
fn clean(folder: &Path) {
    for name in [RECEIVED, OPENED] {
        let entries = std::fs::read_dir(folder.join(name));
        for entry in entries.into_iter().flatten().flatten() {
            let changed = entry.metadata().and_then(|about| about.modified());
            let age = changed.ok().and_then(|time| time.elapsed().ok());
            if age.is_some_and(|age| age > std::time::Duration::from_hours(24))
                && let Err(error) = std::fs::remove_dir_all(entry.path())
            {
                tracing::warn!(%error, "can't clean up {name}");
            }
        }
    }
}

/// A new folder that only the user can read, under `folder/name`.
fn temporary(folder: &Path, name: &str) -> Result<TempDir, Problem> {
    let parent = folder.join(name);
    std::fs::create_dir_all(&parent)?;
    Ok(tempfile::Builder::new().prefix("").tempdir_in(parent)?)
}

impl Ready {
    /// Writes a copy of a file to look at in another program. It can't be
    /// changed, because changes to it would be lost.
    pub async fn copy_to_open(&self, name: &str, content: &[u8]) -> Result<PathBuf, Problem> {
        use std::os::unix::fs::PermissionsExt;
        let folder = temporary(self.hub.folder(), OPENED)?;
        let path = folder.path().join(local_name(name));
        tokio::fs::write(&path, content).await?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400))?;
        // Kept until a later start: the other program reads it when it likes.
        let _ = folder.keep();
        Ok(path)
    }
}
