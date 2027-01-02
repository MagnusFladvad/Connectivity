//! Files that programs have open.

use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use accounts_client::AccountId;
use fuser::{Errno, FileAttr, FopenFlags};

use super::drafts::{Draft, Writer};
use super::lock;
use super::nodes::{Shown, TOP};
use super::source::{Source, read_here};
use super::tree::{Tree, refusal};
use crate::Item;

/// A file that a program has open.
pub(super) struct Handle {
    number: u64,
    /// Whether the program may write.
    writes: bool,
    /// Whether everything it writes goes to the end.
    appends: bool,
    /// What the service had when it was opened.
    item: Option<(AccountId, Item)>,
    /// What is written goes here. A program that only could write has none.
    writer: Mutex<Option<Arc<Writer>>>,
    /// What was read last of what programs wrote.
    draft: Mutex<Option<(Arc<Draft>, Arc<File>)>>,
    /// Where the service's content comes from.
    source: Mutex<Option<Source>>,
}

/// Changes on this computer, away from the threads that answer.
async fn here<T: Send + 'static>(
    change: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, Errno> {
    let done = tokio::task::spawn_blocking(change).await;
    Ok(done.map_err(|_| Errno::EIO)??)
}

impl Tree {
    pub(super) fn handle(&self, handle: u64) -> Result<Arc<Handle>, Errno> {
        lock(&self.handles)
            .get(&handle)
            .cloned()
            .ok_or(Errno::EBADF)
    }

    /// Opens a file. The flags tell the system how to read it.
    pub(super) async fn open(
        &self,
        number: u64,
        writes: bool,
        appends: bool,
    ) -> Result<(u64, FopenFlags), Errno> {
        if number == TOP {
            self.look_at_top().await;
        }
        let (shown, _) = self.file(number)?;
        if writes && !shown.may_change {
            return Err(Errno::EACCES);
        }
        let account = shown.spot.folder.0;
        // Without its size, programs must read until nothing comes.
        let size = shown
            .item
            .as_ref()
            .and_then(|item| self.world.size(&account, item));
        let flags = if shown.item.is_some() && size.is_none() {
            FopenFlags::FOPEN_DIRECT_IO
        } else {
            FopenFlags::empty()
        };
        let opened = Arc::new(Handle {
            number,
            writes,
            appends,
            item: shown.item.map(|item| (account, item)),
            writer: Mutex::default(),
            draft: Mutex::default(),
            source: Mutex::default(),
        });
        // Listed first: who makes a draft of the file from now on finds it.
        let handle = self.world.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.handles).insert(handle, Arc::clone(&opened));
        let ready = self.prepare(&opened);
        if ready.is_err() {
            lock(&self.handles).remove(&handle);
        }
        ready.map(|()| (handle, flags))
    }

    fn prepare(&self, handle: &Handle) -> Result<(), Errno> {
        match self.draft(handle.number) {
            Some(draft) if handle.writes => self.attach(handle, &draft),
            Some(draft) => {
                if let Ok(file) = draft.open() {
                    *lock(&handle.draft) = Some((draft, Arc::new(file)));
                }
                Ok(())
            }
            // One that only reads will read. Who writes may begin anew.
            None if !handle.writes => self.source(handle).map(|_| ()),
            None => Ok(()),
        }
    }

    /// Lets a handle write to a draft.
    fn attach(&self, handle: &Handle, draft: &Arc<Draft>) -> Result<(), Errno> {
        let mut writer = lock(&handle.writer);
        if writer.is_none() {
            *writer = self.world.writer(draft)?.map(Arc::new);
        }
        Ok(())
    }

    fn source(&self, handle: &Handle) -> Result<Source, Errno> {
        let mut source = lock(&handle.source);
        if let Some(source) = &*source {
            return Ok(source.clone());
        }
        let (account, item) = handle.item.as_ref().ok_or(Errno::ESTALE)?;
        Ok(source.insert(self.world.source(account, item)).clone())
    }

    /// The bytes as the file is now: also those that another program wrote.
    pub(super) async fn read(
        &self,
        handle: &Handle,
        offset: u64,
        size: u32,
    ) -> Result<Vec<u8>, Errno> {
        let written = lock(&handle.writer).as_ref().map(|it| Arc::clone(&it.file));
        let file = written.or_else(|| {
            let mut seen = lock(&handle.draft);
            if let Some(draft) = self.draft(handle.number)
                && !seen
                    .as_ref()
                    .is_some_and(|(seen, _)| Arc::ptr_eq(seen, &draft))
                && let Ok(file) = draft.open()
            {
                *seen = Some((draft, Arc::new(file)));
            }
            seen.as_ref().map(|(_, file)| Arc::clone(file))
        });
        let read = match file {
            Some(file) => read_here(file, offset, size).await,
            None => self.source(handle)?.read(offset, size).await,
        };
        read.map_err(|problem| refusal(&problem))
    }

    /// The file on this computer that changes are made in. If there is none yet,
    /// it gets what the service has, unless nothing of that stays.
    async fn writer(&self, number: u64, is_emptied: bool) -> Result<Arc<Writer>, Errno> {
        // One that arrived at the service meanwhile is gone: then the next round
        // finds none.
        while let Some(draft) = self.draft(number) {
            if let Some(writer) = self.world.writer(&draft)? {
                return Ok(Arc::new(writer));
            }
            tokio::task::yield_now().await;
        }
        let making = self.making(number).ok_or(Errno::ENOENT)?;
        let _making = making.lock().await;
        if let Some(draft) = self.draft(number)
            && let Some(writer) = self.world.writer(&draft)?
        {
            return Ok(Arc::new(writer));
        }
        let (shown, is_gone) = self.file(number)?;
        let Some(item) = shown.item.filter(|_| !is_gone) else {
            return Err(Errno::ESTALE);
        };
        if !shown.may_change {
            return Err(Errno::EACCES);
        }
        let begun = self.world.begin()?;
        let begun = if is_emptied {
            begun
        } else {
            let source = self.world.source(&shown.spot.folder.0, &item);
            let whole = source.whole().await;
            let whole = whole.map_err(|problem| refusal(&problem))?;
            here(move || {
                copy(&whole, &begun.file)?;
                Ok(begun)
            })
            .await?
        };
        // It may have got another name meanwhile.
        let (shown, is_gone) = self.file(number)?;
        if is_gone {
            return Err(Errno::ESTALE);
        }
        let writer = self.world.show(begun, &shown.spot, None, Some(&item))?;
        // Who could write all the time writes here too. It is uploaded when the
        // last of them is done.
        let handles: Vec<_> = lock(&self.handles).values().cloned().collect();
        for handle in handles {
            if handle.number == number && handle.writes {
                self.attach(&handle, &writer.draft)?;
            }
        }
        Ok(Arc::new(writer))
    }

    pub(super) async fn write(
        &self,
        handle: &Handle,
        offset: u64,
        bytes: Vec<u8>,
    ) -> Result<u32, Errno> {
        if !handle.writes {
            return Err(Errno::EBADF);
        }
        let attached = lock(&handle.writer).clone();
        let writer = if let Some(writer) = attached {
            writer
        } else {
            let writer = self.writer(handle.number, false).await?;
            Arc::clone(lock(&handle.writer).get_or_insert(writer))
        };
        let appends = handle.appends;
        here(move || {
            writer.change(|file| {
                let at = if appends {
                    file.metadata()?.len()
                } else {
                    offset
                };
                file.write_all_at(&bytes, at)
            })?;
            Ok(u32::try_from(bytes.len()).unwrap_or(u32::MAX))
        })
        .await
    }

    /// Who can change a file without writing to it: by the handle, if there is
    /// one that can.
    async fn changer(
        &self,
        number: u64,
        handle: Option<u64>,
        is_emptied: bool,
    ) -> Result<Arc<Writer>, Errno> {
        let writer = handle
            .and_then(|handle| self.handle(handle).ok())
            .and_then(|handle| lock(&handle.writer).clone());
        match writer {
            Some(writer) => Ok(writer),
            None => self.writer(number, is_emptied).await,
        }
    }

    /// Cuts a file, or makes it longer.
    pub(super) async fn resize(
        &self,
        number: u64,
        handle: Option<u64>,
        size: u64,
    ) -> Result<(), Errno> {
        if number == TOP {
            self.look_at_top().await;
        }
        // Nothing changes.
        if self.draft(number).is_none()
            && let (
                Shown {
                    item: Some(item),
                    spot,
                    ..
                },
                false,
            ) = self.file(number)?
            && self.world.size(&spot.folder.0, &item) == Some(size)
        {
            return Ok(());
        }
        let writer = self.changer(number, handle, size == 0).await?;
        here(move || writer.change(|file| file.set_len(size))).await
    }

    /// Notes when a file was changed, if it is here. The service has its own
    /// idea of it for the others.
    pub(super) async fn date(
        &self,
        number: u64,
        handle: Option<u64>,
        when: SystemTime,
    ) -> Result<(), Errno> {
        let is_open = handle
            .and_then(|handle| self.handle(handle).ok())
            .is_some_and(|handle| lock(&handle.writer).is_some());
        if !is_open && self.draft(number).is_none() {
            return Ok(());
        }
        let writer = self.changer(number, handle, false).await?;
        here(move || writer.change(|file| file.set_modified(when))).await
    }

    /// Writes what is in a file to the disk.
    pub(super) async fn sync(&self, handle: u64) -> Result<(), Errno> {
        let writer = lock(&self.handle(handle)?.writer).clone();
        match writer {
            Some(writer) => here(move || writer.file.sync_all()).await,
            None => Ok(()),
        }
    }

    /// The attributes of a file as a program has it open, also if it is deleted.
    pub(super) fn attributes_open(
        &self,
        number: u64,
        handle: Option<u64>,
    ) -> Result<FileAttr, Errno> {
        let handle = handle.and_then(|handle| self.handle(handle).ok());
        let writer = handle.and_then(|handle| lock(&handle.writer).clone());
        match writer {
            Some(writer) => Ok(self.written(number, &writer.file.metadata()?)),
            None => self.attributes(number),
        }
    }

    pub(super) async fn create_open(
        &self,
        parent: u64,
        name: &OsStr,
        (is_new, appends): (bool, bool),
    ) -> Result<(u64, u64, FopenFlags), Errno> {
        let (number, is_made) = self.create(parent, name).await?;
        if is_new && !is_made {
            return Err(Errno::EEXIST);
        }
        let (handle, flags) = self.open(number, true, appends).await?;
        Ok((number, handle, flags))
    }
}

/// Copies all of a file, which others may read at the same time.
fn copy(from: &File, to: &File) -> std::io::Result<()> {
    let mut bytes = vec![0; 1 << 20];
    let mut at = 0;
    loop {
        match from.read_at(&mut bytes, at)? {
            0 => return Ok(()),
            read => {
                to.write_all_at(&bytes[..read], at)?;
                at += read as u64;
            }
        }
    }
}
