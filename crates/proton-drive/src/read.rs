//! Reading parts of a file: only the blocks that hold the wanted bytes are
//! fetched, and a few are kept in memory. Each block is checked against its
//! hash. The checksum of the whole file can't be checked this way; only
//! [`Drive::download`] does.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use proton_api::{ApiClient, BLOCKS_PAGE, BlockLocation};
use proton_crypto::ContentKey;
use tokio::sync::OnceCell;
use zeroize::Zeroizing;

use crate::download::{RevisionRef, fetch_block};
use crate::drive::Drive;
use crate::node::Node;
use crate::{BLOCK_SIZE, DriveError};

/// Blocks kept in memory for one open file.
const KEPT: usize = 4;
/// Blocks fetched ahead when a file is read in order.
const AHEAD: u32 = 2;

type Block = Arc<OnceCell<Zeroizing<Vec<u8>>>>;

/// One version of a file, open for reading.
#[derive(Clone)]
pub struct FileReader(Arc<Inner>);

struct Inner {
    api: Arc<ApiClient>,
    target: Arc<RevisionRef>,
    content_key: ContentKey,
    layout: Layout,
    locations: tokio::sync::Mutex<HashMap<u32, BlockLocation>>,
    /// The blocks used last, the newest at the end.
    kept: Mutex<VecDeque<(u32, Block)>>,
}

impl Drive {
    /// Opens a file's current version. One call at most, for keys that aren't
    /// known yet; the content is fetched when it is read.
    pub async fn open_file(&self, file: &Node) -> Result<FileReader, DriveError> {
        let revision = file.revision.as_ref().ok_or(DriveError::NotAFile)?;
        let keys = self.link_keys(&file.link_id).await?;
        Ok(FileReader(Arc::new(Inner {
            api: Arc::clone(self.api()),
            target: Arc::new(RevisionRef {
                volume: self.volume_id().clone(),
                link: file.link_id.clone(),
                revision: revision.id.clone(),
            }),
            content_key: keys.file_content()?.0.clone(),
            layout: Layout::new(revision.size, revision.block_sizes.as_deref()),
            locations: tokio::sync::Mutex::default(),
            kept: Mutex::default(),
        })))
    }
}

impl FileReader {
    /// The bytes from `from` on: `length` of them, or fewer at the end of the
    /// file.
    pub async fn read_at(&self, from: u64, length: usize) -> Result<Vec<u8>, DriveError> {
        let mut out = Vec::new();
        while out.len() < length {
            let at = from + len64(out.len());
            let Some((index, inside)) = self.0.layout.find(at) else {
                break;
            };
            let is_going_on = index > 1 && self.0.has(index - 1);
            let block = self.0.block(index).await?;
            if is_going_on {
                self.fetch_ahead(index);
            }
            let Some(plain) = block.get() else {
                break;
            };
            let end = plain.len().min(inside + length - out.len());
            if inside >= end {
                break;
            }
            out.extend_from_slice(&plain[inside..end]);
        }
        Ok(out)
    }

    /// Fetches the next blocks in the background. If that fails, the read that
    /// needs them tries again and tells.
    fn fetch_ahead(&self, index: u32) {
        for next in index + 1..=index + AHEAD {
            if self.0.layout.has(next) && !self.0.has(next) {
                let inner = Arc::clone(&self.0);
                tokio::spawn(async move {
                    if let Err(error) = inner.block(next).await {
                        tracing::debug!(block = next, %error, "can't fetch ahead");
                    }
                });
            }
        }
    }
}

impl Inner {
    fn kept(&self) -> MutexGuard<'_, VecDeque<(u32, Block)>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn has(&self, index: u32) -> bool {
        self.kept().iter().any(|(kept, _)| *kept == index)
    }

    /// A block, fetched once however many ask for it.
    async fn block(&self, index: u32) -> Result<Block, DriveError> {
        let block = {
            let mut kept = self.kept();
            let known = kept.iter().position(|(kept, _)| *kept == index);
            let block = known
                .and_then(|at| kept.remove(at))
                .map_or_else(Block::default, |(_, block)| block);
            kept.push_back((index, Arc::clone(&block)));
            if kept.len() > KEPT {
                kept.pop_front();
            }
            block
        };
        block
            .get_or_try_init(async || {
                let Some(location) = self.location(index).await? else {
                    return self.layout.check(index, Zeroizing::default());
                };
                let (api, target) = (Arc::clone(&self.api), Arc::clone(&self.target));
                let key = self.content_key.clone();
                let (plain, _) = fetch_block(api, target, location, key).await?;
                self.layout.check(index, plain)
            })
            .await?;
        Ok(block)
    }

    /// Where a block is, from a list of up to [`BLOCKS_PAGE`] from it on.
    async fn location(&self, index: u32) -> Result<Option<BlockLocation>, DriveError> {
        let mut locations = self.locations.lock().await;
        if let Some(known) = locations.remove(&index) {
            return Ok(Some(known));
        }
        let RevisionRef {
            volume,
            link,
            revision,
        } = &*self.target;
        let page = self
            .api
            .revision_blocks(volume, link, revision, index, BLOCKS_PAGE)
            .await?;
        locations.extend(page.blocks.into_iter().map(|block| (block.index, block)));
        Ok(locations.remove(&index))
    }
}

/// Which bytes are in which block.
#[derive(Clone, Debug)]
enum Layout {
    /// Where each block ends.
    Known(Vec<u64>),
    /// Not recorded by the uploader: every block but the last is full.
    Full { size: Option<u64> },
}

impl Layout {
    fn new(size: Option<u64>, blocks: Option<&[u64]>) -> Self {
        let ends: Vec<u64> = blocks
            .unwrap_or_default()
            .iter()
            .scan(0u64, |end, size| {
                *end = end.saturating_add(*size);
                Some(*end)
            })
            .collect();
        match ends.last() {
            Some(end) if size.is_none_or(|size| size == *end) => Self::Known(ends),
            _ => Self::Full { size },
        }
    }

    /// The block (from 1) that holds the byte at `at`, and where in it.
    fn find(&self, at: u64) -> Option<(u32, usize)> {
        let (index, start) = match self {
            Self::Known(ends) => {
                let index = ends.partition_point(|end| *end <= at);
                ends.get(index)?;
                let start = index.checked_sub(1).map_or(0, |before| ends[before]);
                (index, start)
            }
            Self::Full { size } => {
                if size.is_some_and(|size| at >= size) {
                    return None;
                }
                let index = at / len64(BLOCK_SIZE);
                (usize::try_from(index).ok()?, index * len64(BLOCK_SIZE))
            }
        };
        let index = u32::try_from(index).ok()?.checked_add(1)?;
        Some((index, usize::try_from(at - start).ok()?))
    }

    /// The bytes a block must have, if that is known.
    fn length(&self, index: u32) -> Option<u64> {
        let before = usize::try_from(index).ok()?.checked_sub(1)?;
        match self {
            Self::Known(ends) => {
                let end = ends.get(before)?;
                let start = before.checked_sub(1).map_or(0, |last| ends[last]);
                Some(end - start)
            }
            Self::Full { size } => {
                let left = (*size)?.saturating_sub(len64(before) * len64(BLOCK_SIZE));
                Some(left.min(len64(BLOCK_SIZE)))
            }
        }
    }

    /// Whether there surely is such a block.
    fn has(&self, index: u32) -> bool {
        self.length(index).is_some_and(|length| length > 0)
    }

    /// A block of another length would put the wrong bytes in the wrong place.
    fn check(
        &self,
        index: u32,
        plain: Zeroizing<Vec<u8>>,
    ) -> Result<Zeroizing<Vec<u8>>, DriveError> {
        match self.length(index) {
            Some(expected) if expected != len64(plain.len()) => Err(DriveError::Integrity(
                format!("block {index} has {} bytes, not {expected}", plain.len()),
            )),
            _ => Ok(plain),
        }
    }
}

fn len64(length: usize) -> u64 {
    u64::try_from(length).expect("a length fits in 64 bits")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: u64 = BLOCK_SIZE as u64;

    #[test]
    fn a_byte_is_found_in_its_block() {
        let known = Layout::new(Some(25), Some(&[10, 10, 5]));
        assert_eq!(known.find(0), Some((1, 0)));
        assert_eq!(known.find(9), Some((1, 9)));
        assert_eq!(known.find(10), Some((2, 0)));
        assert_eq!(known.find(24), Some((3, 4)));
        assert_eq!(known.find(25), None);
        assert!(known.has(3) && !known.has(4) && !known.has(0));
        // Reading ahead asks for blocks further past the end.
        for past in [4, 5, 6, u32::MAX] {
            assert_eq!(known.length(past), None);
            assert!(!known.has(past));
        }

        let full = Layout::new(Some(FULL + 7), None);
        assert_eq!(full.find(FULL - 1), Some((1, BLOCK_SIZE - 1)));
        assert_eq!(full.find(FULL + 6), Some((2, 6)));
        assert_eq!(full.find(FULL + 7), None);
        assert_eq!((full.length(1), full.length(2)), (Some(FULL), Some(7)));
        assert!(full.has(2) && !full.has(3));
        assert!(!full.has(4) && !full.has(u32::MAX));

        assert_eq!(Layout::new(Some(0), Some(&[])).find(0), None);
        assert_eq!(Layout::new(None, None).find(FULL), Some((2, 0)));
    }

    #[test]
    fn sizes_that_dont_add_up_are_not_used() {
        assert!(matches!(
            Layout::new(Some(30), Some(&[10, 10, 5])),
            Layout::Full { size: Some(30) }
        ));
        let huge = Layout::new(None, Some(&[u64::MAX, 5]));
        assert_eq!(huge.length(1), Some(u64::MAX));
    }

    #[test]
    fn a_block_of_another_length_is_refused() {
        let layout = Layout::new(Some(25), Some(&[10, 10, 5]));
        assert!(layout.check(3, Zeroizing::new(vec![0; 5])).is_ok());
        assert!(layout.check(3, Zeroizing::new(vec![0; 4])).is_err());
        assert!(layout.check(1, Zeroizing::default()).is_err());
        let unknown = Layout::new(None, None);
        assert!(unknown.check(9, Zeroizing::default()).is_ok());
    }
}
