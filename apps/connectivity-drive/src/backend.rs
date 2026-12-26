//! What the window and the web page's own routes share.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tempfile::TempDir;
use tokio::sync::OnceCell;

use crate::files::data_folder;
use crate::folders::Folders;
use crate::{Hub, Item, Problem, Transfers};

/// The accounts' files and the transfers, ready to use.
#[derive(Clone)]
pub struct Ready {
    /// The accounts' files.
    pub hub: Arc<Hub>,
    /// The transfers.
    pub transfers: Transfers,
    /// The accounts in the file manager.
    pub folders: Folders,
}

/// The app behind its pages. It connects when it is first needed.
#[derive(Clone, Default)]
pub struct Backend(Arc<Inner>);

#[derive(Default)]
struct Inner {
    ready: OnceCell<Ready>,
    /// What browsers have sent and isn't uploaded yet.
    received: Mutex<HashMap<String, Arc<TempDir>>>,
}

impl Backend {
    /// One that is connected already.
    #[cfg(test)]
    pub(crate) fn with(hub: Hub, folders: Folders) -> Self {
        let hub = Arc::new(hub);
        let ready = Ready {
            transfers: Transfers::new(Arc::clone(&hub)),
            hub,
            folders,
        };
        Self(Arc::new(Inner {
            ready: OnceCell::new_with(Some(ready)),
            received: Mutex::default(),
        }))
    }

    /// Connects to Accounts, the first time.
    pub async fn ready(&self) -> Result<Ready, Problem> {
        let ready = self.0.ready.get_or_try_init(async || {
            let hub = Arc::new(Hub::connect().await?);
            clean(hub.folder());
            hub.forget_gone().await?;
            Ok::<_, Problem>(Ready {
                transfers: Transfers::new(Arc::clone(&hub)),
                folders: Folders::of(&hub),
                hub,
            })
        });
        Ok(ready.await?.clone())
    }

    /// A folder for files that a browser sends, by a name nobody can guess.
    pub fn receive(&self) -> Result<String, Problem> {
        let folder = temporary(&data_folder(), RECEIVED)?;
        let name = format!("{:032x}", rand::random::<u128>());
        let mut received = self
            .0
            .received
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        received.insert(name.clone(), Arc::new(folder));
        Ok(name)
    }

    /// The folder of [`Self::receive`].
    #[must_use]
    pub fn received(&self, name: &str) -> Option<Arc<TempDir>> {
        let received = self
            .0
            .received
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        received.get(name).cloned()
    }

    /// Forgets such a folder. It is deleted when nobody uses it any more.
    pub fn forget(&self, name: &str) {
        let mut received = self
            .0
            .received
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        received.remove(name);
    }
}

const RECEIVED: &str = "received";
const OPENED: &str = "opened";
const PACKED: &str = "packed";

/// Deletes what earlier runs left behind. What is less than a day old may be
/// in use by another window or by the program that opened it.
fn clean(folder: &Path) {
    for name in [RECEIVED, OPENED, PACKED] {
        for entry in std::fs::read_dir(folder.join(name))
            .into_iter()
            .flatten()
            .flatten()
        {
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

/// Where a file from a browser goes in `folder`: only ever inside it.
#[must_use]
pub(crate) fn inside(folder: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    let safe = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (safe && relative.file_name().is_some()).then(|| folder.join(relative))
}

impl Ready {
    /// Downloads a copy of a file to look at in another program. The copy
    /// can't be changed, because changes to it would be lost.
    pub async fn copy_to_open(
        &self,
        account: &accounts_client::AccountId,
        item: &Item,
    ) -> Result<PathBuf, Problem> {
        use std::os::unix::fs::PermissionsExt;
        let folder = temporary(self.hub.folder(), OPENED)?;
        let path = folder.path().join(crate::files::local_name(&item.name));
        let files = self.hub.files(account).await?;
        let mut file = tokio::fs::File::create_new(&path).await?;
        files.download(&item.id, None, &mut file).await?;
        tokio::io::AsyncWriteExt::flush(&mut file).await?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400))?;
        // Kept until the next start: the other program reads it when it likes.
        let _ = folder.keep();
        Ok(path)
    }

    /// Downloads items as one ZIP file, for browsers.
    pub(crate) async fn pack(
        &self,
        items: Vec<(accounts_client::AccountId, Item)>,
    ) -> Result<std::fs::File, Problem> {
        let folder = temporary(self.hub.folder(), PACKED)?;
        let to = folder.path().join("files");
        std::fs::create_dir(&to)?;
        for (account, item) in items {
            let id = self.transfers.start(crate::Job::Download {
                account,
                item,
                version: None,
                to: to.clone(),
            });
            let over = self.transfers.wait(id).await.ok_or(Problem::Cancelled)?;
            match over.status {
                crate::Status::Done => {}
                crate::Status::Failed(problem) => return Err(problem),
                _ => return Err(Problem::Cancelled),
            }
        }
        let packed = tokio::task::spawn_blocking(move || {
            let mut zip = zip::ZipWriter::new(tempfile::tempfile_in(folder.path())?);
            add(&mut zip, &to, "")?;
            let mut file = zip.finish().map_err(std::io::Error::other)?;
            std::io::Seek::rewind(&mut file)?;
            Ok::<_, Problem>(file)
        });
        packed
            .await
            .map_err(|error| Problem::Other(error.to_string()))?
    }
}

/// Adds everything in `folder`, uncompressed: what is large is so already.
fn add(zip: &mut zip::ZipWriter<std::fs::File>, folder: &Path, under: &str) -> Result<(), Problem> {
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = format!("{under}{}", entry.file_name().to_string_lossy());
        let about = entry.metadata()?;
        if about.is_dir() {
            zip.add_directory(&*name, options)
                .map_err(std::io::Error::other)?;
            add(zip, &entry.path(), &format!("{name}/"))?;
        } else {
            let large = about.len() >= u64::from(u32::MAX);
            zip.start_file(&*name, options.large_file(large))
                .map_err(std::io::Error::other)?;
            std::io::copy(&mut std::fs::File::open(entry.path())?, zip)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_writes_only_in_its_folder() {
        let folder = Path::new("/tmp/x");
        assert_eq!(
            inside(folder, "Trip/a.txt"),
            Some(folder.join("Trip/a.txt"))
        );
        for bad in ["", "/etc/passwd", "../a", "Trip/../../a", "./a"] {
            assert_eq!(inside(folder, bad), None, "{bad}");
        }
    }
}
