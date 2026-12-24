//! Uploads. Files of at most 128 KiB go up in one request;
//! larger ones as a draft, its blocks, and a commit.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bytes::Bytes;
use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::client::{Auth, Body};
use crate::storage::StorageTarget;
use crate::{AddressId, ApiClient, ApiError, LinkId, RevisionId, VolumeId};

/// Largest file sent in a single request (Proton's SDK, `SmallUploadSizeLimit`).
pub const SMALL_FILE_LIMIT: u64 = 128 * 1024;
/// Most blocks to ask upload links for in one `drive/blocks` call.
pub const BLOCKS_PER_REQUEST: usize = 15;

/// Body of `POST drive/v2/volumes/{vol}/files`: a new file, as a draft.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct CreateFileDraft {
    /// Folder to create it in.
    #[serde(rename = "ParentLinkID")]
    pub parent_link_id: LinkId,
    /// Name encrypted to the parent key, signed.
    pub name: String,
    /// Name hash.
    pub hash: String,
    /// MIME type.
    #[serde(rename = "MIMEType")]
    pub mime_type: String,
    /// New armored node key (AEAD-capable).
    pub node_key: String,
    /// Its passphrase, encrypted to the parent key.
    pub node_passphrase: String,
    /// Detached signature over the passphrase.
    pub node_passphrase_signature: String,
    /// Content session key encrypted to the node key (base64).
    pub content_key_packet: String,
    /// Signature over the content session key, by the node key.
    pub content_key_packet_signature: String,
    /// The signing address's email.
    pub signature_address: String,
    /// This install's ID, so its own unfinished drafts can be found later.
    #[serde(rename = "ClientUID")]
    pub client_uid: String,
    /// Size rounded down to 100 000 bytes, for an early quota check; `None`
    /// below that (Proton asks clients not to send exact sizes).
    pub intended_upload_size: Option<u64>,
}

/// A draft file or revision waiting for blocks and a commit.
#[derive(Clone, Debug, Deserialize)]
pub struct FileDraft {
    /// The file.
    #[serde(rename = "ID", alias = "LinkID")]
    pub link_id: LinkId,
    /// The draft revision.
    #[serde(rename = "RevisionID")]
    pub revision_id: RevisionId,
}

/// What the server needs to check uploaded blocks.
#[derive(Clone, Debug)]
pub struct VerificationData {
    /// 32 bytes; each block's token is this XOR the block's first 32 bytes.
    pub verification_code: Vec<u8>,
    /// The content key packet (base64) the blocks must decrypt with.
    pub content_key_packet: String,
}

/// One encrypted block, ready to ask an upload link for.
#[derive(Clone, Debug)]
pub struct UploadedBlock {
    /// 1-based block index.
    pub index: u32,
    /// The block's signature, encrypted (armored).
    pub enc_signature: String,
    /// Verification token (32 bytes).
    pub verification_token: Vec<u8>,
}

/// Body of `POST drive/blocks`.
#[derive(Clone, Debug)]
pub struct BlockUploadRequest {
    /// The signing address.
    pub address_id: AddressId,
    /// Volume.
    pub volume_id: VolumeId,
    /// The file.
    pub link_id: LinkId,
    /// The draft revision.
    pub revision_id: RevisionId,
    /// Up to [`BLOCKS_PER_REQUEST`] blocks.
    pub blocks: Vec<UploadedBlock>,
}

/// Body of the commit: `PUT …/files/{link}/revisions/{rev}`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct CommitRevision {
    /// Signature over the concatenated block hashes, by the address key.
    pub manifest_signature: String,
    /// The signing address's email.
    pub signature_address: String,
    /// Encrypted extended attributes (size, mtime, block sizes, SHA1).
    #[serde(rename = "XAttr")]
    pub xattr: String,
}

/// Metadata of a new small file (multipart part `Metadata`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewSmallFile {
    /// Folder to create it in.
    #[serde(rename = "ParentLinkID")]
    pub parent_link_id: LinkId,
    /// Encrypted name.
    pub name: String,
    /// Name hash.
    pub name_hash: String,
    /// New armored node key.
    pub node_key: String,
    /// Its passphrase.
    pub node_passphrase: String,
    /// Signature over the passphrase.
    pub node_passphrase_signature: String,
    /// The signing address's email.
    pub signature_email: String,
    /// MIME type.
    #[serde(rename = "MIMEType")]
    pub mime_type: String,
    /// Content key packet (base64).
    pub content_key_packet: String,
    /// Signature over the content session key.
    pub content_key_packet_signature: String,
    /// Signature over the block hash.
    pub manifest_signature: String,
    /// The block's encrypted signature; `None` for an empty file.
    pub content_block_enc_signature: Option<String>,
    /// The block's verification token (base64); `None` for an empty file.
    pub content_block_verification_token: Option<String>,
    /// Encrypted extended attributes.
    #[serde(rename = "XAttr")]
    pub xattr: String,
}

/// Metadata of a new version of a small file.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewSmallRevision {
    /// The version this one replaces.
    #[serde(rename = "CurrentRevisionID")]
    pub current_revision_id: RevisionId,
    /// The signing address's email.
    pub signature_email: String,
    /// Signature over the block hash.
    pub manifest_signature: String,
    /// The block's encrypted signature; `None` for an empty file.
    pub content_block_enc_signature: Option<String>,
    /// Verification token (base64); `None` for an empty file.
    pub content_block_verification_token: Option<String>,
    /// Encrypted extended attributes.
    #[serde(rename = "XAttr")]
    pub xattr: String,
}

/// Rounds a size down as Proton asks.
#[must_use]
pub fn intended_upload_size(size: u64) -> Option<u64> {
    const PRECISION: u64 = 100_000;
    (size > PRECISION).then_some(size / PRECISION * PRECISION)
}

/// Encodes a verification token for the small-upload metadata.
#[must_use]
pub fn encode_token(token: &[u8]) -> String {
    BASE64.encode(token)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DraftResponse {
    file: FileDraft,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RevisionResponse {
    revision: NewRevision,
}

#[derive(Deserialize)]
struct NewRevision {
    #[serde(rename = "ID")]
    id: RevisionId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct VerificationResponse {
    verification_code: String,
    content_key_packet: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BlockLinksResponse {
    upload_links: Vec<StorageTarget>,
}

#[derive(Deserialize)]
struct Empty {}

impl ApiClient {
    /// `POST drive/v2/volumes/{vol}/files`: starts a new file as a draft.
    pub async fn create_file_draft(
        &self,
        volume: &VolumeId,
        draft: &CreateFileDraft,
    ) -> Result<FileDraft, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files");
        Ok(self.post::<DraftResponse>(&path, draft).await?.file)
    }

    /// `POST drive/v2/volumes/{vol}/files/{link}/revisions`: starts a new version.
    pub async fn create_revision_draft(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        current: &RevisionId,
        client_uid: &str,
        size: u64,
    ) -> Result<RevisionId, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files/{link}/revisions");
        let body = serde_json::json!({
            "CurrentRevisionID": current,
            "ClientUID": client_uid,
            "IntendedUploadSize": intended_upload_size(size),
        });
        Ok(self
            .post::<RevisionResponse>(&path, &body)
            .await?
            .revision
            .id)
    }

    /// `GET …/links/{link}/revisions/{rev}/verification`.
    pub async fn verification_data(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        revision: &RevisionId,
    ) -> Result<VerificationData, ApiError> {
        let path =
            format!("drive/v2/volumes/{volume}/links/{link}/revisions/{revision}/verification");
        let response: VerificationResponse = self.get(&path).await?;
        let verification_code = BASE64
            .decode(response.verification_code)
            .map_err(|e| ApiError::Decode(format!("VerificationCode isn't base64: {e}")))?;
        Ok(VerificationData {
            verification_code,
            content_key_packet: response.content_key_packet,
        })
    }

    /// `POST drive/blocks`: upload links for up to [`BLOCKS_PER_REQUEST`] blocks.
    ///
    /// # Panics
    ///
    /// If given more than [`BLOCKS_PER_REQUEST`] blocks (a caller bug).
    pub async fn request_block_upload(
        &self,
        request: &BlockUploadRequest,
    ) -> Result<Vec<StorageTarget>, ApiError> {
        assert!(
            request.blocks.len() <= BLOCKS_PER_REQUEST,
            "at most {BLOCKS_PER_REQUEST} blocks per request, got {}",
            request.blocks.len()
        );
        let blocks: Vec<serde_json::Value> = request
            .blocks
            .iter()
            .map(|block| {
                serde_json::json!({
                    "Index": block.index,
                    "EncSignature": block.enc_signature,
                    "Verifier": { "Token": BASE64.encode(&block.verification_token) },
                })
            })
            .collect();
        let body = serde_json::json!({
            "AddressID": request.address_id,
            "VolumeID": request.volume_id,
            "LinkID": request.link_id,
            "RevisionID": request.revision_id,
            "BlockList": blocks,
            "ThumbnailList": [],
        });
        Ok(self
            .post::<BlockLinksResponse>("drive/blocks", &body)
            .await?
            .upload_links)
    }

    /// `PUT …/files/{link}/revisions/{rev}`: makes the draft the current version.
    pub async fn commit_revision(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        revision: &RevisionId,
        commit: &CommitRevision,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files/{link}/revisions/{revision}");
        let mut body = serde_json::to_value(commit)
            .map_err(|e| ApiError::Decode(format!("can't encode commit: {e}")))?;
        body["ChecksumVerified"] = serde_json::Value::Bool(true);
        body["Photo"] = serde_json::Value::Null;
        let _: Empty = self.put(&path, &body).await?;
        Ok(())
    }

    /// `DELETE …/files/{link}/revisions/{rev}`: drops an unfinished or older version.
    pub async fn delete_revision(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        revision: &RevisionId,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files/{link}/revisions/{revision}");
        let _: Empty = self.delete(&path).await?;
        Ok(())
    }

    /// `POST drive/v2/volumes/{vol}/files/small`: a whole new small file in one
    /// request. `block` is the encrypted content (`None` for an empty file),
    /// `thumbnail` an encrypted small picture of it.
    pub async fn upload_small_file(
        &self,
        volume: &VolumeId,
        metadata: &NewSmallFile,
        block: Option<Bytes>,
        thumbnail: Option<Bytes>,
    ) -> Result<FileDraft, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files/small");
        self.small_upload(&path, metadata, block, thumbnail).await
    }

    /// `POST …/files/{link}/revisions/small`: a new version of a small file in
    /// one request.
    pub async fn upload_small_revision(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        metadata: &NewSmallRevision,
        block: Option<Bytes>,
    ) -> Result<FileDraft, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files/{link}/revisions/small");
        self.small_upload(&path, metadata, block, None).await
    }

    async fn small_upload(
        &self,
        path: &str,
        metadata: &impl Serialize,
        block: Option<Bytes>,
        thumbnail: Option<Bytes>,
    ) -> Result<FileDraft, ApiError> {
        let mut metadata = serde_json::to_value(metadata)
            .map_err(|e| ApiError::Decode(format!("can't encode metadata: {e}")))?;
        metadata["ChecksumVerified"] = serde_json::Value::Bool(true);
        if metadata.get("ParentLinkID").is_some() {
            metadata["Photo"] = serde_json::Value::Null;
        }
        let metadata = serde_json::to_vec(&metadata)
            .map_err(|e| ApiError::Decode(format!("can't encode metadata: {e}")))?;
        self.call(
            Method::POST,
            path,
            Body::SmallUpload {
                metadata,
                block,
                thumbnail,
            },
            Auth::Session,
        )
        .await
    }
}
