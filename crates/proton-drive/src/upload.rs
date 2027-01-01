//! Uploads: files of at most 128 KiB in one request, larger
//! ones as a draft, its blocks and a commit. Every block is decrypted back
//! before it's sent, as the SDK does, so a broken encryption never reaches
//! Proton.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::SystemTime;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bytes::Bytes;
use proton_api::{
    ApiClient, ApiError, BLOCKS_PER_REQUEST, BlockUploadRequest, CommitRevision, CreateFileDraft,
    LinkId, LinkState, NewSmallFile, NewSmallRevision, RevisionId, SMALL_FILE_LIMIT, StorageTarget,
    UploadedBlock,
};
use proton_crypto::{
    ContentKey, EncryptedBlock, FileXattr, NewContentKey, NewNodeKey, NodeKind, PrivateKey,
    Verification,
};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use zeroize::Zeroizing;

use crate::download::BLOCK_TRIES;
use crate::drive::{self, Drive, LinkKeys};
use crate::error;
use crate::node::{self, Node, NodeType, Revision};
use crate::{DriveError, mime};

/// Plain size of a block (the SDK's `FILE_CHUNK_SIZE`).
pub const BLOCK_SIZE: usize = 4 * 1024 * 1024;
/// Blocks of one file in flight at once (the client caps all transfers at 6).
const UPLOADS_PER_FILE: usize = 5;
/// The verification code of a small upload: the key packet's last bytes.
const VERIFICATION_CODE_LEN: usize = 32;

/// Follows an upload, and can hold it back.
pub trait OnItsWay: Send + Sync {
    /// Ready when the next block may be sent; else wakes the task then.
    fn poll_may_go(&self, cx: &mut Context<'_>) -> Poll<()>;
    /// Proton has received this many more bytes of the content. Files up to
    /// 128 KiB go in one piece and are not reported.
    fn received(&self, bytes: u64);
}

/// What to upload.
pub struct FileContent<R> {
    /// The content.
    pub reader: R,
    /// Its size; reading a different amount fails the upload.
    pub size: u64,
    /// Modification time, recorded in the extended attributes.
    pub modified: SystemTime,
    /// Who follows it.
    pub way: Option<Arc<dyn OnItsWay>>,
}

/// The keys that encrypt and sign a file's content.
#[derive(Clone)]
struct ContentKeys {
    node_key: PrivateKey,
    content_key: ContentKey,
    key_packet: String,
    signer: PrivateKey,
}

/// A new file's keys and name, made before anything is sent.
struct NewFile {
    node: NewNodeKey,
    content_key: NewContentKey,
    encrypted_name: String,
    hash: String,
    mime_type: String,
}

/// A small file, encrypted and signed, ready for its one request.
struct SmallUpload {
    block: Option<Bytes>,
    enc_signature: Option<String>,
    verification_token: Option<String>,
    manifest_signature: String,
    xattr: String,
    size: u64,
    sha1: String,
    modification_time: i64,
}

impl SmallUpload {
    fn revision(&self, id: RevisionId, signature_email: &str) -> Revision {
        let block_sizes = if self.size == 0 {
            Vec::new()
        } else {
            vec![self.size]
        };
        Revision {
            id,
            size: Some(self.size),
            modification_time: Some(self.modification_time),
            sha1: Some(self.sha1.clone()),
            block_sizes: Some(block_sizes),
            encrypted_size: self.block.as_ref().map_or(0, |b| len64(b.len())),
            signature_email: Some(signature_email.to_owned()),
            attributes_verified: Verification::Valid,
            thumbnails: Vec::new(),
        }
    }
}

impl Drive {
    /// Uploads a new file. A taken name fails with [`DriveError::NameTaken`],
    /// unless an unfinished upload of this install holds it: that draft is
    /// removed and the upload tried once more. Calls: 1 for small files,
    /// 4 + ⌈blocks/15⌉ + blocks otherwise.
    pub async fn upload_file<R: AsyncRead + Unpin + Send>(
        &self,
        parent: &LinkId,
        name: &str,
        mut content: FileContent<R>,
    ) -> Result<Node, DriveError> {
        let parent_keys = self.link_keys(parent).await?;
        let parent_hash_key = parent_keys.folder_hash_key(parent)?.clone();
        let parent_key = parent_keys.keys.key.clone();
        let signer = self.signer().key.clone();
        let plain_name = name.to_owned();
        let (new, content_key, encrypted_name, hash) = drive::blocking(move || {
            let new = proton_crypto::generate_node_key(NodeKind::File, &parent_key, &signer)?;
            let content_key = proton_crypto::generate_content_key(&new.keys.key)?;
            let encrypted_name =
                proton_crypto::encrypt_name(&plain_name, &parent_key, None, &signer)?;
            let hash = proton_crypto::lookup_hash(&plain_name, parent_hash_key.as_bytes());
            Ok((new, content_key, encrypted_name, hash))
        })
        .await?;
        let new_file = NewFile {
            node: new,
            content_key,
            encrypted_name,
            hash,
            mime_type: mime::for_name(name).to_owned(),
        };
        let (link_id, revision) = self.create_file(parent, &new_file, &mut content).await?;
        let NewFile {
            node: new,
            content_key,
            encrypted_name,
            hash,
            mime_type,
        } = new_file;
        self.remember(
            link_id.clone(),
            LinkKeys {
                parent: Some(parent.clone()),
                node_type: NodeType::File,
                name: name.to_owned(),
                encrypted_name,
                name_hash: Some(hash.clone()),
                keys: new.keys,
                anonymous_key: false,
                hash_key: None,
                content_key: Some(content_key.key),
                content_key_packet: Some(content_key.key_packet),
            },
        );
        Ok(Node::created(
            link_id,
            parent.clone(),
            name.to_owned(),
            hash,
            Some((mime_type, revision)),
        ))
    }

    /// Sends a new file: in one request if small, else as a draft, blocks and
    /// a commit (the draft is removed if that fails).
    async fn create_file<R: AsyncRead + Unpin + Send>(
        &self,
        parent: &LinkId,
        file: &NewFile,
        content: &mut FileContent<R>,
    ) -> Result<(LinkId, Revision), DriveError> {
        let keys = ContentKeys {
            node_key: file.node.keys.key.clone(),
            content_key: file.content_key.key.clone(),
            key_packet: file.content_key.key_packet.clone(),
            signer: self.signer().key.clone(),
        };
        let email = &self.signer().email;
        if content.size <= SMALL_FILE_LIMIT {
            let small = encrypt_small(content, &keys).await?;
            let metadata = NewSmallFile {
                parent_link_id: parent.clone(),
                name: file.encrypted_name.clone(),
                name_hash: file.hash.clone(),
                node_key: file.node.armored_key.clone(),
                node_passphrase: file.node.armored_passphrase.clone(),
                node_passphrase_signature: file.node.armored_passphrase_signature.clone(),
                signature_email: email.clone(),
                mime_type: file.mime_type.clone(),
                content_key_packet: file.content_key.key_packet.clone(),
                content_key_packet_signature: file.content_key.armored_signature.clone(),
                manifest_signature: small.manifest_signature.clone(),
                content_block_enc_signature: small.enc_signature.clone(),
                content_block_verification_token: small.verification_token.clone(),
                xattr: small.xattr.clone(),
            };
            let created = self
                .freeing_own_draft(parent, &file.hash, || {
                    self.api().upload_small_file(
                        self.volume_id(),
                        &metadata,
                        small.block.clone(),
                        None,
                    )
                })
                .await?;
            let revision = small.revision(created.revision_id, email);
            return Ok((created.link_id, revision));
        }
        let request = CreateFileDraft {
            parent_link_id: parent.clone(),
            name: file.encrypted_name.clone(),
            hash: file.hash.clone(),
            mime_type: file.mime_type.clone(),
            node_key: file.node.armored_key.clone(),
            node_passphrase: file.node.armored_passphrase.clone(),
            node_passphrase_signature: file.node.armored_passphrase_signature.clone(),
            content_key_packet: file.content_key.key_packet.clone(),
            content_key_packet_signature: file.content_key.armored_signature.clone(),
            signature_address: email.clone(),
            client_uid: self.client_uid().to_owned(),
            intended_upload_size: proton_api::intended_upload_size(content.size),
        };
        let draft = self
            .freeing_own_draft(parent, &file.hash, || {
                self.api().create_file_draft(self.volume_id(), &request)
            })
            .await?;
        match self
            .upload_blocks(&draft.link_id, &draft.revision_id, &keys, content)
            .await
        {
            Ok(revision) => Ok((draft.link_id, revision)),
            Err(error) => {
                self.delete_draft(&draft.link_id).await;
                Err(error)
            }
        }
    }

    /// Uploads a new version of a file, replacing `current`. If `current`
    /// isn't the file's version on Proton any more, fails with
    /// [`DriveError::OutOfSync`] (the sync engine makes that an edit conflict,
    /// spec D2). Calls: as [`Drive::upload_file`].
    pub async fn upload_revision<R: AsyncRead + Unpin + Send>(
        &self,
        file: &LinkId,
        current: &RevisionId,
        mut content: FileContent<R>,
    ) -> Result<Revision, DriveError> {
        let link = self.link_keys(file).await?;
        let (content_key, key_packet) = link.file_content()?;
        let keys = ContentKeys {
            node_key: link.keys.key.clone(),
            content_key: content_key.clone(),
            key_packet: key_packet.to_owned(),
            signer: self.signer().key.clone(),
        };
        let email = self.signer().email.clone();
        if content.size <= SMALL_FILE_LIMIT {
            let small = encrypt_small(&mut content, &keys).await?;
            let metadata = NewSmallRevision {
                current_revision_id: current.clone(),
                signature_email: email.clone(),
                manifest_signature: small.manifest_signature.clone(),
                content_block_enc_signature: small.enc_signature.clone(),
                content_block_verification_token: small.verification_token.clone(),
                xattr: small.xattr.clone(),
            };
            let created = self
                .freeing_own_version(file, || {
                    self.api().upload_small_revision(
                        self.volume_id(),
                        file,
                        &metadata,
                        small.block.clone(),
                    )
                })
                .await?;
            return Ok(small.revision(created.revision_id, &email));
        }
        let revision = self
            .freeing_own_version(file, || {
                self.api().create_revision_draft(
                    self.volume_id(),
                    file,
                    current,
                    self.client_uid(),
                    content.size,
                )
            })
            .await?;
        match self
            .upload_blocks(file, &revision, &keys, &mut content)
            .await
        {
            Ok(revision) => Ok(revision),
            Err(error) => {
                if let Err(cleanup) = self
                    .api()
                    .delete_revision(self.volume_id(), file, &revision)
                    .await
                {
                    tracing::warn!(%file, %cleanup, "can't remove an unfinished version");
                }
                Err(error)
            }
        }
    }

    /// Runs `create` (a new version of `file`); if an unfinished new version
    /// of this install's holds the file (an upload stopped by a crash or a
    /// kill), that draft version is removed and `create` runs once more, as
    /// Proton's SDK does. Another install's draft fails with
    /// [`DriveError::VersionInProgress`], to be tried again later.
    async fn freeing_own_version<T, F, Fut>(
        &self,
        file: &LinkId,
        create: F,
    ) -> Result<T, DriveError>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<T, ApiError>>,
    {
        let error = match create().await {
            Ok(created) => return Ok(created),
            Err(error) => error,
        };
        match error.revision_draft_conflict() {
            Some((draft, Some(client))) if client == self.client_uid() => {
                tracing::info!(%file, "removing an unfinished new version of ours");
                self.api()
                    .delete_revision(self.volume_id(), file, &RevisionId::new(draft))
                    .await
                    .map_err(DriveError::from_api)?;
                create().await.map_err(DriveError::from_api)
            }
            _ => Err(DriveError::from_api(error)),
        }
    }

    /// Runs `create`; if the name is held by an unfinished upload of this
    /// install, removes that draft and runs it once more (the SDK does the same).
    async fn freeing_own_draft<T, F, Fut>(
        &self,
        parent: &LinkId,
        hash: &str,
        create: F,
    ) -> Result<T, DriveError>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<T, ApiError>>,
    {
        match create().await.map_err(DriveError::from_api) {
            // Proton names the draft that is in the way, or only a taken name.
            Err(taken @ (DriveError::NameTaken { .. } | DriveError::VersionInProgress)) => {
                if self.remove_own_draft(parent, hash).await? {
                    create().await.map_err(DriveError::from_api)
                } else {
                    Err(taken)
                }
            }
            other => other,
        }
    }

    /// Removes this install's draft holding `hash` in `parent`, if there is one.
    async fn remove_own_draft(&self, parent: &LinkId, hash: &str) -> Result<bool, DriveError> {
        let answer = self
            .api()
            .check_available_hashes(
                self.volume_id(),
                parent,
                &[hash.to_owned()],
                Some(self.client_uid()),
            )
            .await?;
        let own = answer.pending_hashes.into_iter().find(|pending| {
            pending.hash == hash && pending.client_uid.as_deref() == Some(self.client_uid())
        });
        let Some(draft) = own else {
            return Ok(false);
        };
        tracing::info!(draft = %draft.link_id, "removing an unfinished upload of ours");
        let results = self
            .api()
            .delete_drafts(self.volume_id(), std::slice::from_ref(&draft.link_id))
            .await?;
        Ok(results.iter().all(|result| result.result.is_ok()))
    }

    /// Best-effort removal of a draft whose upload failed. It only goes when
    /// Proton still says it is a draft: a commit whose answer was lost may have
    /// gone through, and then this is the user's file, which is never deleted
    /// for good. When that can't be told, the draft stays; the next try
    /// finds it by its name and removes it as our own (`freeing_own_draft`).
    async fn delete_draft(&self, draft: &LinkId) {
        match self
            .api()
            .link_details(self.volume_id(), std::slice::from_ref(draft))
            .await
        {
            Ok(details) => {
                let state = details.first().map(|d| d.link.state);
                if state != Some(LinkState::Draft) {
                    tracing::info!(%draft, ?state, "not removing an upload that isn't a draft");
                    return;
                }
            }
            Err(error) => {
                tracing::warn!(%draft, %error, "can't tell if an unfinished upload is still a draft; leaving it");
                return;
            }
        }
        let outcome = self
            .api()
            .delete_drafts(self.volume_id(), std::slice::from_ref(draft))
            .await
            .map(|results| results.into_iter().find_map(|r| r.result.err()));
        match outcome {
            Ok(None) => {}
            Ok(Some(error)) | Err(error) => {
                tracing::warn!(%draft, %error, "can't remove an unfinished upload");
            }
        }
    }

    /// Encrypts, uploads and commits the blocks of a draft revision.
    async fn upload_blocks<R: AsyncRead + Unpin + Send>(
        &self,
        link: &LinkId,
        revision: &RevisionId,
        keys: &ContentKeys,
        content: &mut FileContent<R>,
    ) -> Result<Revision, DriveError> {
        let verification = self
            .api()
            .verification_data(self.volume_id(), link, revision)
            .await?;
        let theirs = proton_crypto::decrypt_content_key(
            &verification.content_key_packet,
            None,
            &keys.node_key,
            &[],
        )?
        .value;
        if theirs.session_key().export_bytes().as_ref()
            != keys.content_key.session_key().export_bytes().as_ref()
        {
            return Err(DriveError::Integrity(
                "Proton's content key isn't the one the file is encrypted with".to_owned(),
            ));
        }
        let code = Arc::new(verification.verification_code);
        let slots = Arc::new(Semaphore::new(UPLOADS_PER_FILE));
        let mut in_flight: JoinSet<Result<(), ApiError>> = JoinSet::new();
        let mut totals = Totals::default();
        loop {
            let plain = read_batch(content, &mut totals).await?;
            if plain.is_empty() {
                break;
            }
            let encrypted = encrypt_blocks(plain, keys, &code).await?;
            // At most two batches in memory: this one, and the one uploading.
            finish(&mut in_flight).await?;
            let first_index = u32::try_from(totals.hashes.len() + 1).expect("block count fits");
            let blocks = encrypted
                .iter()
                .zip(first_index..)
                .map(|((block, token), index)| UploadedBlock {
                    index,
                    enc_signature: block.enc_signature.clone(),
                    verification_token: token.clone(),
                })
                .collect();
            let template = BlockUploadRequest {
                address_id: self.signer().id.clone(),
                volume_id: self.volume_id().clone(),
                link_id: link.clone(),
                revision_id: revision.clone(),
                blocks: Vec::new(),
            };
            let request = BlockUploadRequest {
                blocks,
                ..template.clone()
            };
            let targets = self.api().request_block_upload(&request).await?;
            let mut uploaded = request.blocks.into_iter();
            for ((block, _), index) in encrypted.into_iter().zip(first_index..) {
                // Kept to ask for a fresh link if this block's upload fails.
                let single = BlockUploadRequest {
                    blocks: uploaded.next().into_iter().collect(),
                    ..template.clone()
                };
                let target = targets
                    .iter()
                    .find(|target| target.index == index)
                    .cloned()
                    .ok_or_else(|| ApiError::Decode(format!("no upload link for block {index}")))?;
                totals.hashes.push(block.hash);
                totals.encrypted_size += len64(block.data.len());
                let api = Arc::clone(self.api());
                let slots = Arc::clone(&slots);
                let data = Bytes::from(block.data);
                let way = content.way.clone();
                let size = totals.block_sizes[totals.hashes.len() - 1];
                in_flight.spawn(async move {
                    let _slot = slots.acquire_owned().await.expect("never closed");
                    if let Some(way) = &way {
                        std::future::poll_fn(|cx| way.poll_may_go(cx)).await;
                    }
                    upload_block(&api, &single, target, data).await?;
                    if let Some(way) = way {
                        way.received(size);
                    }
                    Ok(())
                });
            }
        }
        finish(&mut in_flight).await?;
        if totals.size != content.size {
            return Err(changed_while_uploading());
        }
        self.commit(link, revision, keys, totals, content.modified)
            .await
    }

    /// Signs the manifest, encrypts the attributes, and makes the draft
    /// revision the file's current one.
    async fn commit(
        &self,
        link: &LinkId,
        revision: &RevisionId,
        keys: &ContentKeys,
        totals: Totals,
        modified: SystemTime,
    ) -> Result<Revision, DriveError> {
        let sha1 = hex::encode(totals.sha1.finalize());
        let (mtime_secs, mtime_nanos) = node::unix_time(modified);
        let xattr = FileXattr::new(
            mtime_secs,
            mtime_nanos,
            totals.size,
            totals.block_sizes.clone(),
            sha1.clone(),
        );
        let signing = keys.clone();
        let hashes = totals.hashes;
        let (manifest_signature, xattr) = drive::blocking(move || {
            let manifest = proton_crypto::manifest(&hashes);
            Ok((
                proton_crypto::sign_manifest(&manifest, &signing.signer)?,
                proton_crypto::encrypt_xattr(&xattr.to_json(), &signing.node_key, &signing.signer)?,
            ))
        })
        .await?;
        let commit = CommitRevision {
            manifest_signature,
            signature_address: self.signer().email.clone(),
            xattr,
        };
        self.api()
            .commit_revision(self.volume_id(), link, revision, &commit)
            .await
            .map_err(DriveError::from_api)?;
        Ok(Revision {
            id: revision.clone(),
            size: Some(totals.size),
            modification_time: Some(mtime_secs),
            sha1: Some(sha1),
            block_sizes: Some(totals.block_sizes),
            encrypted_size: totals.encrypted_size,
            signature_email: Some(self.signer().email.clone()),
            attributes_verified: Verification::Valid,
            thumbnails: Vec::new(),
        })
    }
}

/// What has been read and encrypted so far.
#[derive(Default)]
struct Totals {
    sha1: Sha1,
    size: u64,
    block_sizes: Vec<u64>,
    hashes: Vec<[u8; 32]>,
    encrypted_size: u64,
}

/// Reads the next batch of up to 15 blocks (empty at the end), counting what
/// was read; more than the announced size fails at once.
async fn read_batch<R: AsyncRead + Unpin>(
    content: &mut FileContent<R>,
    totals: &mut Totals,
) -> Result<Vec<Zeroizing<Vec<u8>>>, DriveError> {
    let mut batch = Vec::new();
    while batch.len() < BLOCKS_PER_REQUEST {
        let block = read_block(&mut content.reader).await?;
        if block.is_empty() {
            break;
        }
        totals.size += len64(block.len());
        if totals.size > content.size {
            return Err(changed_while_uploading());
        }
        totals.sha1.update(&block);
        totals.block_sizes.push(len64(block.len()));
        let last = block.len() < BLOCK_SIZE;
        batch.push(block);
        if last {
            break;
        }
    }
    Ok(batch)
}

/// Uploads one block; a failure gets a fresh upload link (links expire) and is
/// tried again, up to [`BLOCK_TRIES`] times in all.
async fn upload_block(
    api: &ApiClient,
    request: &BlockUploadRequest,
    mut target: StorageTarget,
    data: Bytes,
) -> Result<(), ApiError> {
    let mut tries = 1;
    loop {
        match api.upload_block(&target, data.clone()).await {
            Ok(()) => return Ok(()),
            Err(error) if tries < BLOCK_TRIES && error::api_error_worth_retrying(&error) => {
                tracing::debug!(block = target.index, %error, "uploading a block again");
                tries += 1;
                let index = target.index;
                target = api
                    .request_block_upload(request)
                    .await?
                    .into_iter()
                    .find(|fresh| fresh.index == index)
                    .ok_or_else(|| ApiError::Decode(format!("no upload link for block {index}")))?;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Waits for every block upload in flight; the first failure stops the rest.
async fn finish(in_flight: &mut JoinSet<Result<(), ApiError>>) -> Result<(), DriveError> {
    while let Some(done) = in_flight.join_next().await {
        drive::joined(done)?;
    }
    Ok(())
}

fn changed_while_uploading() -> DriveError {
    DriveError::Integrity("the file changed while uploading".to_owned())
}

fn len64(len: usize) -> u64 {
    u64::try_from(len).expect("a length fits in 64 bits")
}

/// [`SMALL_FILE_LIMIT`] in bytes.
const SMALL_BYTES: usize = 128 * 1024;
const _: () = assert!(SMALL_BYTES as u64 == SMALL_FILE_LIMIT);

/// Reads up to one block; shorter only at the end of the content. Wiped once
/// dropped, and big enough never to move (moving would leave a copy).
async fn read_block<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Zeroizing<Vec<u8>>, DriveError> {
    let mut block = Zeroizing::new(Vec::with_capacity(BLOCK_SIZE + 64));
    let limit = len64(BLOCK_SIZE);
    reader.take(limit).read_to_end(&mut block).await?;
    Ok(block)
}

/// Encrypts blocks in parallel on the blocking pool, in order.
async fn encrypt_blocks(
    blocks: Vec<Zeroizing<Vec<u8>>>,
    keys: &ContentKeys,
    code: &Arc<Vec<u8>>,
) -> Result<Vec<(EncryptedBlock, Vec<u8>)>, DriveError> {
    let tasks: Vec<_> = blocks
        .into_iter()
        .map(|plain| {
            let keys = keys.clone();
            let code = Arc::clone(code);
            tokio::task::spawn_blocking(move || encrypt_checked(&plain, &keys, &code))
        })
        .collect();
    let mut encrypted = Vec::with_capacity(tasks.len());
    for task in tasks {
        encrypted.push(drive::joined(task.await)?);
    }
    Ok(encrypted)
}

/// Encrypts one block, checks it decrypts back, and makes its verification
/// token (SDK `upload/cryptoService.ts`, `verifyBlock`).
fn encrypt_checked(
    plain: &[u8],
    keys: &ContentKeys,
    code: &[u8],
) -> Result<(EncryptedBlock, Vec<u8>), DriveError> {
    let block =
        proton_crypto::encrypt_block(plain, &keys.content_key, &keys.node_key, &keys.signer)?;
    if proton_crypto::decrypt_block(&block.data, &keys.content_key)?.as_slice() != plain {
        return Err(DriveError::Integrity(
            "a block didn't decrypt back to its content".to_owned(),
        ));
    }
    let token = proton_crypto::verification_token(code, &block.data);
    Ok((block, token))
}

/// Reads a small file whole and encrypts it, its manifest and its attributes.
async fn encrypt_small<R: AsyncRead + Unpin>(
    content: &mut FileContent<R>,
    keys: &ContentKeys,
) -> Result<SmallUpload, DriveError> {
    // Wiped once dropped, and big enough never to move.
    let capacity = usize::try_from(content.size).unwrap_or(0).min(SMALL_BYTES) + 64;
    let mut data = Zeroizing::new(Vec::with_capacity(capacity));
    (&mut content.reader)
        .take(content.size + 1)
        .read_to_end(&mut data)
        .await?;
    if len64(data.len()) != content.size {
        return Err(changed_while_uploading());
    }
    let keys = keys.clone();
    let modified = content.modified;
    drive::blocking(move || {
        let size = len64(data.len());
        let sha1 = hex::encode(Sha1::digest(&data));
        let (mtime_secs, mtime_nanos) = node::unix_time(modified);
        let (block, enc_signature, verification_token, hashes, block_sizes) = if data.is_empty() {
            (None, None, None, Vec::new(), Vec::new())
        } else {
            let packet = BASE64.decode(&keys.key_packet).map_err(|_| {
                DriveError::Integrity("the content key packet isn't base64".to_owned())
            })?;
            let code = &packet[packet.len().saturating_sub(VERIFICATION_CODE_LEN)..];
            let (block, token) = encrypt_checked(&data, &keys, code)?;
            (
                Some(Bytes::from(block.data)),
                Some(block.enc_signature),
                Some(proton_api::encode_token(&token)),
                vec![block.hash],
                vec![size],
            )
        };
        let manifest_signature =
            proton_crypto::sign_manifest(&proton_crypto::manifest(&hashes), &keys.signer)?;
        let xattr = FileXattr::new(mtime_secs, mtime_nanos, size, block_sizes, sha1.clone());
        let xattr = proton_crypto::encrypt_xattr(&xattr.to_json(), &keys.node_key, &keys.signer)?;
        Ok(SmallUpload {
            block,
            enc_signature,
            verification_token,
            manifest_signature,
            xattr,
            size,
            sha1,
            modification_time: mtime_secs,
        })
    })
    .await
}
