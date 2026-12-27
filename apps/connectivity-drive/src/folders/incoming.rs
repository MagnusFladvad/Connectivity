//! Files that programs put in an account's folder. Each is kept in a file
//! without a name until it is uploaded, which happens when the program closes
//! it: the program waits for that, and is told if it fails.

use std::fs::File;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use tokio::sync::Mutex as Turn;

use crate::{Content, DriveService, ItemId, Problem};

/// Names that desktops and programs put beside files for themselves. They are
/// nothing the user added, so they don't go to the service.
const OWN: &[&str] = &[
    ".directory",
    ".hidden",
    ".Trash",
    ".goutputstream-",
    ".fuse_hidden",
    ".~lock.",
];

/// Whether something with this name may be added.
pub(super) fn may_add(name: &str) -> bool {
    !OWN.iter().any(|own| name.starts_with(own))
}

/// The real name of a file that is called a part, as file managers do until it
/// is whole. `None` for any other name.
pub(super) fn whole_name(name: &str) -> Option<&str> {
    name.strip_suffix(".part").filter(|whole| !whole.is_empty())
}

/// A file on its way to the service.
pub(super) struct Incoming {
    /// The number of its folder, and its name.
    pub folder: u64,
    pub name: String,
    pub copy: File,
    about: Mutex<About>,
    /// One upload at a time. What it became at the service.
    sent: Turn<Option<ItemId>>,
}

#[derive(Clone, Copy)]
struct About {
    /// When its content changed, by the program that wrote it.
    changed: SystemTime,
    /// Whether the service lacks something of it.
    is_new: bool,
}

impl Incoming {
    pub(super) fn new(folder: u64, name: String, copy: File) -> Arc<Self> {
        Arc::new(Self {
            folder,
            name,
            copy,
            about: Mutex::new(About {
                changed: SystemTime::now(),
                is_new: true,
            }),
            sent: Turn::default(),
        })
    }

    fn about(&self) -> MutexGuard<'_, About> {
        self.about.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn changed(&self) -> SystemTime {
        self.about().changed
    }

    /// Notes that a program wrote to it.
    pub(super) fn touch(&self) {
        *self.about() = About {
            changed: SystemTime::now(),
            is_new: true,
        };
    }

    pub(super) fn is_part(&self) -> bool {
        whole_name(&self.name).is_some()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.copy.metadata().is_ok_and(|about| about.len() == 0)
    }

    /// Notes when its content changed. A copy keeps the original's time.
    pub(super) fn set_changed(&self, when: SystemTime) {
        self.about().changed = when;
    }

    /// Forgets what was written, if the program was stopped in the middle.
    pub(super) fn abandon(&self) {
        self.about().is_new = false;
    }

    /// Uploads it, if the service lacks something of it.
    pub(super) async fn send(
        &self,
        files: &dyn DriveService,
        folder: &ItemId,
    ) -> Result<(), Problem> {
        self.send_as(files, folder, &self.name).await
    }

    /// The same, with another name.
    pub(super) async fn send_as(
        &self,
        files: &dyn DriveService,
        folder: &ItemId,
        name: &str,
    ) -> Result<(), Problem> {
        let mut sent = self.sent.lock().await;
        let Some(content) = self.content().await? else {
            return Ok(());
        };
        let done = match &*sent {
            Some(id) => files.upload_version(id, content).await,
            None => match files.upload(folder, name, content).await {
                Ok(item) => {
                    *sent = Some(item.id);
                    Ok(())
                }
                Err(problem) => Err(problem),
            },
        };
        self.is_done(done)
    }

    /// What to upload. `None` if the service has it all.
    async fn content(&self) -> Result<Option<Content>, Problem> {
        let about = *self.about();
        if !about.is_new {
            return Ok(None);
        }
        let mut copy = tokio::fs::File::from_std(self.copy.try_clone()?);
        tokio::io::AsyncSeekExt::rewind(&mut copy).await?;
        let size = copy.metadata().await?.len();
        // What is written from now on is new again.
        self.about().is_new = false;
        Ok(Some(Content {
            reader: Box::new(copy),
            size,
            modified: about.changed,
        }))
    }

    fn is_done(&self, done: Result<(), Problem>) -> Result<(), Problem> {
        if done.is_err() {
            self.about().is_new = true;
        }
        done
    }

    /// Whether it is at the service, whole.
    pub(super) fn is_sent(&self) -> bool {
        let sent = self.sent.try_lock().is_ok_and(|sent| sent.is_some());
        sent && !self.about().is_new
    }

    /// What it is at the service, if it is there. Waits for an upload.
    pub(super) async fn sent(&self) -> Option<ItemId> {
        self.sent.lock().await.clone()
    }
}

/// Whether a process is being stopped by a signal. What it has written may
/// then be only a part.
pub(super) fn is_killed(thread: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{thread}/stat")).is_ok_and(|text| ends_by_signal(&text))
}

/// The same, by its `/proc/<id>/stat`. The last field is how it ends, and the
/// lowest bits of that are the signal.
fn ends_by_signal(stat: &str) -> bool {
    let ends = stat.trim_end().rsplit(' ').next();
    ends.and_then(|ends| ends.parse::<u32>().ok())
        .is_some_and(|ends| ends & 0x7f != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_programs_keep_for_themselves_is_not_added() {
        for name in [".directory", ".Trash-1000", ".~lock.budget.ods#"] {
            assert!(!may_add(name), "{name}");
        }
        for name in ["budget.ods", ".bashrc", "directory", "~notes"] {
            assert!(may_add(name), "{name}");
        }
    }

    #[test]
    fn a_program_that_is_stopped_is_known() {
        assert!(!ends_by_signal("12 (a b) R 1 2 3 0\n"));
        // `exit 1`, which is 256.
        assert!(!ends_by_signal("12 (a b) R 1 2 3 256\n"));
        assert!(ends_by_signal("12 (a b) R 1 2 3 15\n"));
    }
}
