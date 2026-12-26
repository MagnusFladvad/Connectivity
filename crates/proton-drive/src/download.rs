//! Downloads: the revision's block list a page at a time, up
//! to five blocks at once, each checked against its hash, decrypted off the
//! async threads and written in order. The manifest signature is checked at
//! the end and reported, not refused; a wrong size or SHA1 is refused.

use std::collections::VecDeque;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bytes::Bytes;
use proton_api::{
    ApiClient, ApiError, BLOCKS_PAGE, BlockLocation, LinkId, RevisionId, Thumbnail, VolumeId,
};
use proton_crypto::{ContentKey, PrivateKey, Verification};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::DriveError;
use crate::drive::{self, Drive};
use crate::node::{Node, Revision};

/// Blocks of one file downloading at once (the SDK's
/// `MAX_DOWNLOAD_BLOCK_SIZE`, as Proton's Drive CLI).
const DOWNLOADS_PER_FILE: usize = 10;
/// Tries per block, the first included.
pub(crate) const BLOCK_TRIES: u32 = 3;

/// A download that goes on from what an earlier one already wrote: the first
/// `blocks` blocks (`bytes` plain bytes, hashed so far in `sha1`) are in the
/// output already and aren't fetched again.
#[derive(Clone)]
pub struct Resume {
    /// Whole blocks already written.
    pub blocks: u32,
    /// Their plain size.
    pub bytes: u64,
    /// SHA1 over those bytes.
    pub sha1: Sha1,
}

/// What a download wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloaded {
    /// Bytes written.
    pub size: u64,
    /// SHA1 of the content (lowercase hex).
    pub sha1: String,
    /// Whether the uploader's manifest signature checked out.
    pub verification: Verification,
}

/// The revision a block belongs to.
pub(crate) struct RevisionRef {
    pub volume: VolumeId,
    pub link: LinkId,
    pub revision: RevisionId,
}

type BlockTask = JoinHandle<Result<(Zeroizing<Vec<u8>>, [u8; 32]), DriveError>>;

/// Downloads in flight, oldest first; stops them all if dropped early.
struct Window(VecDeque<BlockTask>);

impl Drop for Window {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// Running totals of what was written.
struct Written {
    size: u64,
    sha1: Sha1,
    hashes: Vec<[u8; 32]>,
}

impl Written {
    /// Nothing written yet, or what `resume` says is.
    fn start(resume: Option<Resume>) -> Self {
        match resume {
            Some(resume) => Self {
                size: resume.bytes,
                sha1: resume.sha1,
                hashes: Vec::new(),
            },
            None => Self {
                size: 0,
                sha1: Sha1::new(),
                hashes: Vec::new(),
            },
        }
    }

    async fn next(
        &mut self,
        task: BlockTask,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<(), DriveError> {
        let (plain, hash) = drive::joined(task.await)?;
        out.write_all(&plain).await?;
        self.sha1.update(&plain);
        self.size += u64::try_from(plain.len()).expect("a length fits in 64 bits");
        self.hashes.push(hash);
        Ok(())
    }
}

impl Drive {
    /// Downloads a file's current version into `out`. Calls: ⌈blocks/20⌉
    /// block-list pages (one more when the attributes don't list the block
    /// sizes) plus one per block (and one more per expired link).
    ///
    /// # Panics
    ///
    /// Never: the expectations are invariants of the download window.
    pub async fn download(
        &self,
        file: &Node,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<Downloaded, DriveError> {
        self.download_from(file, out, None).await
    }

    /// [`Drive::download`], going on after `resume`'s blocks if
    /// given: the block list is read from the start (the manifest needs every
    /// block's hash), but only the blocks after the written ones are fetched
    /// and written. The result still has to match the size and SHA1 recorded
    /// for the revision, so a wrong earlier part is refused.
    ///
    /// # Errors
    ///
    /// When a block, its manifest, or the integrity checks fail.
    ///
    /// # Panics
    ///
    /// If the download window is unexpectedly empty or the block count does
    /// not fit in `usize`.
    pub async fn download_from(
        &self,
        file: &Node,
        out: &mut (impl AsyncWrite + Unpin),
        resume: Option<Resume>,
    ) -> Result<Downloaded, DriveError> {
        let revision = file.revision.as_ref().ok_or(DriveError::NotAFile)?;
        let keys = self.link_keys(&file.link_id).await?;
        let content_key = keys.file_content()?.0.clone();
        let target = Arc::new(RevisionRef {
            volume: self.volume_id().clone(),
            link: file.link_id.clone(),
            revision: revision.id.clone(),
        });

        let mut window = Window(VecDeque::new());
        let skip = resume.as_ref().map_or(0, |r| r.blocks);
        let mut written = Written::start(resume);
        let mut manifest_signature = None;
        let mut signature_email = None;
        let mut thumbnails = Vec::new();
        // With the block count from the attributes, the last page needn't be
        // followed by an empty one.
        let block_count = revision.block_sizes.as_ref().map(Vec::len);
        let mut expected = 1u32;
        loop {
            let page = self
                .api()
                .revision_blocks(
                    &target.volume,
                    &target.link,
                    &target.revision,
                    expected,
                    BLOCKS_PAGE,
                )
                .await?;
            if expected == 1 {
                manifest_signature = page.manifest_signature;
                signature_email = page.signature_email;
                thumbnails = page.thumbnails;
            }
            let count = page.blocks.len();
            for block in page.blocks {
                if block.index != expected {
                    return Err(DriveError::Integrity(format!(
                        "Proton sent block {} where block {expected} belongs",
                        block.index
                    )));
                }
                expected += 1;
                if block.index <= skip {
                    // Written before: its hash goes in the manifest, nothing is fetched.
                    written.hashes.push(listed_hash(&block)?);
                    continue;
                }
                if window.0.len() >= DOWNLOADS_PER_FILE {
                    let oldest = window.0.pop_front().expect("the window isn't empty");
                    written.next(oldest, out).await?;
                }
                let task = fetch_block(
                    Arc::clone(self.api()),
                    Arc::clone(&target),
                    block,
                    content_key.clone(),
                );
                window.0.push_back(tokio::spawn(task));
            }
            let fetched = usize::try_from(expected - 1).expect("a block count fits");
            if count == 0 || block_count.is_some_and(|total| fetched >= total) {
                break;
            }
        }
        while let Some(task) = window.0.pop_front() {
            written.next(task, out).await?;
        }
        out.flush().await?;

        let verification = self
            .verify_manifest(
                manifest_signature.as_deref(),
                signature_email.as_deref(),
                &keys.keys.key,
                &thumbnails,
                &written.hashes,
            )
            .await?;
        if !verification.is_valid() {
            tracing::warn!(file = %file.link_id, ?verification, "the file's signature doesn't check out");
        }
        let sha1 = hex::encode(written.sha1.finalize());
        check_recorded(revision, written.size, &sha1)?;
        Ok(Downloaded {
            size: written.size,
            sha1,
            verification,
        })
    }
}

impl Drive {
    /// Checks the manifest signature with the uploader's keys (the node key for
    /// anonymous uploads). A failure is reported, not refused.
    async fn verify_manifest(
        &self,
        signature: Option<&str>,
        signature_email: Option<&str>,
        node_key: &PrivateKey,
        thumbnails: &[Thumbnail],
        blocks: &[[u8; 32]],
    ) -> Result<Verification, DriveError> {
        let Some(signature) = signature else {
            return Ok(Verification::NotSigned);
        };
        self.book().resolve(self.api(), signature_email).await?;
        let signers = self.book().keys(signature_email, node_key);
        Ok(match manifest(thumbnails, blocks) {
            Ok(manifest) => proton_crypto::verify_manifest(&manifest, signature, &signers),
            Err(reason) => Verification::Invalid(reason),
        })
    }
}

/// What arrived must be what the uploader recorded: a different size or SHA1
/// is refused.
fn check_recorded(revision: &Revision, size: u64, sha1: &str) -> Result<(), DriveError> {
    if let Some(recorded) = revision.size
        && recorded != size
    {
        return Err(DriveError::Integrity(format!(
            "{size} bytes arrived, the file has {recorded}"
        )));
    }
    if let Some(recorded) = &revision.sha1
        && !recorded.eq_ignore_ascii_case(sha1)
    {
        return Err(DriveError::Integrity(
            "the content's SHA1 isn't the one recorded".to_owned(),
        ));
    }
    Ok(())
}

/// The signed manifest: the thumbnail hashes in the order Proton lists them,
/// then the block hashes (SDK `fileDownloader.ts`).
fn manifest(thumbnails: &[Thumbnail], blocks: &[[u8; 32]]) -> Result<Vec<u8>, String> {
    let mut manifest = Vec::new();
    for thumbnail in thumbnails {
        let hash = BASE64
            .decode(&thumbnail.hash)
            .map_err(|_| format!("thumbnail {}'s hash isn't base64", thumbnail.thumbnail_id))?;
        manifest.extend(hash);
    }
    manifest.extend(proton_crypto::manifest(blocks));
    Ok(manifest)
}

/// A block's hash as the block list gives it (32 bytes, base64).
fn listed_hash(block: &BlockLocation) -> Result<[u8; 32], DriveError> {
    BASE64
        .decode(&block.hash)
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .ok_or_else(|| DriveError::Integrity(format!("block {}'s hash isn't base64", block.index)))
}

/// Downloads one block, checks its hash and decrypts it. A block that fails is
/// fetched again with a fresh link, up to [`BLOCK_TRIES`] times in all; being offline or throttled ends it at once, since the whole download
/// is retried later.
pub(crate) async fn fetch_block(
    api: Arc<ApiClient>,
    target: Arc<RevisionRef>,
    block: BlockLocation,
    content_key: ContentKey,
) -> Result<(Zeroizing<Vec<u8>>, [u8; 32]), DriveError> {
    let index = block.index;
    let expected_hash = BASE64
        .decode(&block.hash)
        .map_err(|_| DriveError::Integrity(format!("block {index}'s hash isn't base64")))?;
    let mut location = block;
    let mut tries = 1;
    loop {
        match fetch_once(&api, &location, &expected_hash, &content_key).await {
            Ok(done) => return Ok(done),
            Err(error) if tries < BLOCK_TRIES && error.is_worth_retrying() => {
                tracing::debug!(block = index, %error, "fetching a block again");
                tries += 1;
                location = api
                    .revision_blocks(&target.volume, &target.link, &target.revision, index, 1)
                    .await?
                    .blocks
                    .into_iter()
                    .find(|b| b.index == index)
                    .ok_or_else(|| DriveError::Integrity(format!("block {index} is gone")))?;
            }
            Err(error) => return Err(error),
        }
    }
}

async fn fetch_once(
    api: &ApiClient,
    location: &BlockLocation,
    expected_hash: &[u8],
    content_key: &ContentKey,
) -> Result<(Zeroizing<Vec<u8>>, [u8; 32]), DriveError> {
    let index = location.index;
    let encrypted = transfer(api, location).await?;
    let expected_hash = expected_hash.to_vec();
    let content_key = content_key.clone();
    drive::blocking(move || {
        let hash = proton_crypto::block_hash(&encrypted);
        if hash[..] != expected_hash[..] {
            return Err(DriveError::Integrity(format!(
                "block {index} isn't what was uploaded"
            )));
        }
        Ok((
            proton_crypto::decrypt_block(&encrypted, &content_key)?,
            hash,
        ))
    })
    .await
}

async fn transfer(api: &ApiClient, block: &BlockLocation) -> Result<Bytes, ApiError> {
    let (Some(url), Some(token)) = (&block.bare_url, &block.token) else {
        return Err(ApiError::Decode(format!(
            "block {} came without a download link",
            block.index
        )));
    };
    api.download_block(url, token).await
}
