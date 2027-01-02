//! Copies of files that stay on this computer, as their rules say.
//!
//! Each is one version of one file. Only what arrived whole is ever there: a
//! copy gets its place once the service's checks are done. Only the user can
//! read the folder.

use std::fs::File;
use std::io::{Seek, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use accounts_client::AccountId;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use tokio::io::AsyncWrite;
use tokio::sync::watch;

use crate::rules::Spot;
use crate::{Item, ItemId, Problem};

/// How many bytes the computer keeps free for everything else.
const FREE: u64 = 1_000_000_000;

/// The copies in one folder. Several processes may use it.
#[derive(Clone)]
pub struct Kept {
    folder: PathBuf,
    changed: Arc<watch::Sender<u64>>,
    /// How many bytes stay free.
    free: u64,
}

/// A copy that is being written.
pub struct Filling {
    kept: Kept,
    file: tempfile::NamedTempFile,
    to: PathBuf,
}

/// A name for a file made of an ID, whatever is in it.
fn safe(id: &str) -> String {
    URL_SAFE_NO_PAD.encode(id)
}

/// The ID of such a name.
fn unsafe_again(name: &std::ffi::OsStr) -> Option<String> {
    String::from_utf8(URL_SAFE_NO_PAD.decode(name.to_str()?).ok()?).ok()
}

/// The parts of a name that is longer than file systems take.
fn parts(name: &str) -> impl Iterator<Item = &str> {
    // Base64 has only letters of one byte.
    (0..name.len())
        .step_by(200)
        .map(|at| &name[at..name.len().min(at + 200)])
}

impl Kept {
    /// The copies in `folder/kept`.
    #[must_use]
    pub fn of(folder: &Path) -> Self {
        Self {
            folder: folder.join("kept"),
            changed: Arc::default(),
            free: FREE,
        }
    }

    /// The same copies, on a computer that is full.
    #[cfg(test)]
    pub(crate) fn when_full(mut self) -> Self {
        self.free = u64::MAX / 2;
        self
    }

    /// Whether the computer has room for this many bytes more, and for
    /// everything else. If it can't tell, writing will.
    #[must_use]
    pub fn has_room(&self, bytes: u64) -> bool {
        let there = self.folder.ancestors().find(|folder| folder.exists());
        let about = there.and_then(|folder| nix::sys::statvfs::statvfs(folder).ok());
        about.is_none_or(|about| {
            // How wide these are differs between systems.
            #[allow(clippy::useless_conversion)]
            let (blocks, size) = (
                u64::from(about.blocks_available()),
                u64::from(about.fragment_size()),
            );
            blocks.saturating_mul(size) >= self.free.saturating_add(bytes)
        })
    }

    /// Counts up when a copy comes or goes in this process.
    #[must_use]
    pub fn watch(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// The folder with the copy of a file.
    fn home(&self, account: &AccountId, id: &ItemId) -> PathBuf {
        let mut home = self.folder.join(safe(&account.0)).join(safe(&id.scope));
        home.extend(parts(&safe(&id.item)));
        home
    }

    /// Where the copy of this version of a file is. Without a version, there is
    /// none: nothing would tell when it is out of date.
    fn place(&self, account: &AccountId, item: &Item) -> Option<PathBuf> {
        // The dot is in no other name, as base64 has none.
        let version = safe(item.version.as_deref()?);
        let version = parts(&version).next()?;
        Some(self.home(account, &item.id).join(format!("v.{version}")))
    }

    /// Whether the file is here as it is now at the service.
    #[must_use]
    pub fn has(&self, account: &AccountId, item: &Item) -> bool {
        self.place(account, item).is_some_and(|at| at.is_file())
    }

    /// The copy, to read.
    #[must_use]
    pub fn open(&self, account: &AccountId, item: &Item) -> Option<File> {
        File::open(self.place(account, item)?).ok()
    }

    /// Begins a copy. Nothing is there before [`Filling::finish`].
    pub fn fill(&self, account: &AccountId, item: &Item) -> Result<Filling, Problem> {
        let to = self.place(account, item).ok_or(Problem::NotAFile)?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.folder)?;
        Ok(Filling {
            kept: self.clone(),
            file: tempfile::Builder::new()
                .prefix("part-")
                .tempfile_in(&self.folder)?,
            to,
        })
    }

    /// Removes the copy of a file, whichever version it is. Who has it open can
    /// go on reading it.
    pub fn remove(&self, account: &AccountId, id: &ItemId) -> Result<(), Problem> {
        for entry in std::fs::read_dir(self.home(account, id))
            .into_iter()
            .flatten()
        {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with("v.") {
                std::fs::remove_file(entry.path())?;
                self.tell();
            }
        }
        Ok(())
    }

    /// Every file that has a copy here.
    #[must_use]
    pub fn all(&self) -> Vec<(AccountId, ItemId)> {
        let mut all = Vec::new();
        for account in entries(&self.folder) {
            let Some(name) = unsafe_again(&account.file_name()) else {
                continue;
            };
            for scope in entries(&account.path()) {
                let Some(scope_name) = unsafe_again(&scope.file_name()) else {
                    continue;
                };
                find(&scope.path(), "", &mut |item| {
                    if let Some(item) = unsafe_again(item.as_ref()) {
                        all.push((AccountId(name.clone()), ItemId::new(&scope_name, &item)));
                    }
                });
            }
        }
        all
    }

    /// Removes the copies of accounts for which `stays` is false, and what a
    /// crash left behind.
    pub fn clean(&self, stays: impl Fn(&AccountId) -> bool) -> Result<(), Problem> {
        for entry in entries(&self.folder) {
            if let Some(account) = unsafe_again(&entry.file_name())
                && entry.path().is_dir()
            {
                if !stays(&AccountId(account)) {
                    std::fs::remove_dir_all(entry.path())?;
                    self.tell();
                }
                continue;
            }
            // Another process may be writing it now.
            let changed = entry.metadata().and_then(|about| about.modified());
            let age = changed.ok().and_then(|when| when.elapsed().ok());
            if age.is_some_and(|age| age > std::time::Duration::from_hours(24)) {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    fn tell(&self) {
        self.changed.send_modify(|count| *count += 1);
    }
}

fn entries(folder: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(folder).into_iter().flatten().flatten()
}

/// Finds the folders with a copy. Their names, one in the other, are the ID.
fn find(folder: &Path, name: &str, found: &mut impl FnMut(String)) {
    let mut has_copy = false;
    for entry in entries(folder) {
        let part = entry.file_name().to_string_lossy().into_owned();
        if part.starts_with("v.") {
            has_copy = true;
        } else {
            find(&entry.path(), &format!("{name}{part}"), found);
        }
    }
    if has_copy {
        found(name.to_owned());
    }
}

impl Filling {
    /// The file, to read what has arrived.
    pub fn reader(&self) -> std::io::Result<File> {
        self.file.as_file().try_clone()
    }

    /// Makes it the file's copy, in place of an older version. Call it only
    /// when everything has arrived and is right.
    pub fn finish(self) -> Result<File, Problem> {
        let Self { kept, file, to } = self;
        file.as_file().sync_all()?;
        let home = to.parent().unwrap_or(&kept.folder);
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(home)?;
        let mut copy = file
            .persist(&to)
            .map_err(|error| Problem::from(error.error))?;
        for entry in entries(home) {
            let is_copy = entry.file_name().to_string_lossy().starts_with("v.");
            if is_copy && entry.path() != to {
                std::fs::remove_file(entry.path())?;
            }
        }
        copy.rewind()?;
        kept.tell();
        Ok(copy)
    }
}

impl AsyncWrite for Filling {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Poll::Ready(self.file.write(bytes))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// What a copy on this computer belongs to, for its rule.
impl From<(AccountId, ItemId)> for Spot {
    fn from((account, item): (AccountId, ItemId)) -> Self {
        Self::Item(account, item)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use tokio::io::AsyncWriteExt;

    use super::*;
    use crate::Kind;
    use crate::testing::item;

    fn file(version: &str) -> Item {
        let mut one = item("a", Kind::File);
        // As long as IDs are, and with what no file's name can have.
        one.id = ItemId::new("sha/red", &"x/y=".repeat(70));
        one.version = Some(version.to_owned());
        one
    }

    async fn put(kept: &Kept, account: &AccountId, item: &Item, text: &str) {
        let mut filling = kept.fill(account, item).expect("begins");
        filling.write_all(text.as_bytes()).await.expect("writes");
        assert!(!kept.has(account, item));
        filling.finish().expect("keeps");
    }

    #[tokio::test]
    async fn only_whole_copies_of_the_version_now_are_there() {
        let folder = tempfile::tempdir().expect("a folder");
        let (kept, account) = (Kept::of(folder.path()), AccountId("one".to_owned()));
        let (old, new) = (file("1"), file("2"));
        drop(kept.fill(&account, &old).expect("begins"));
        assert!(!kept.has(&account, &old) && kept.all().is_empty());
        put(&kept, &account, &old, "old").await;
        assert!(kept.has(&account, &old) && !kept.has(&account, &new));
        let mut open = kept.open(&account, &old).expect("is there");
        put(&kept, &account, &new, "new").await;
        assert!(!kept.has(&account, &old) && kept.has(&account, &new));
        assert_eq!(kept.all(), [(account.clone(), new.id.clone())]);
        kept.remove(&account, &new.id).expect("removes");
        assert!(!kept.has(&account, &new) && kept.all().is_empty());
        let mut text = String::new();
        open.read_to_string(&mut text).expect("goes on");
        assert_eq!(text, "old");
    }

    #[tokio::test]
    async fn copies_go_with_their_account() {
        let folder = tempfile::tempdir().expect("a folder");
        let kept = Kept::of(folder.path());
        let [one, two] = ["one", "two"].map(|name| AccountId(name.to_owned()));
        for account in [&one, &two] {
            put(&kept, account, &file("1"), "text").await;
        }
        kept.clean(|account| *account == two).expect("cleans");
        assert_eq!(kept.all(), [(two, file("1").id)]);
    }
}
