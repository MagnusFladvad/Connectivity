//! Finding a revision's blocks.

use serde::{Deserialize, Serialize};

use crate::{ApiClient, ApiError, LinkId, RevisionId, VolumeId};

/// Blocks per revision page (Proton's JS SDK, `BLOCKS_PAGE_SIZE`).
pub const BLOCKS_PAGE: u32 = 20;

/// Where one encrypted block is, and its hash.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct BlockLocation {
    /// 1-based index.
    pub index: u32,
    /// Base64 SHA-256 of the encrypted block.
    pub hash: String,
    /// Storage URL.
    #[serde(rename = "BareURL")]
    pub bare_url: Option<String>,
    /// Storage token.
    pub token: Option<String>,
}

/// A thumbnail of a revision (added by Proton's apps). Its hash is part of the
/// manifest, ahead of the block hashes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Thumbnail {
    /// Thumbnail ID.
    #[serde(rename = "ThumbnailID")]
    pub thumbnail_id: String,
    /// Proton's thumbnail type (1 small, 2 large, …).
    #[serde(rename = "Type")]
    pub thumbnail_type: u8,
    /// Base64 SHA-256 of the encrypted thumbnail.
    pub hash: String,
}

/// A page of a revision's blocks.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RevisionBlocks {
    /// Signature over the thumbnail hashes and then the block hashes; checked
    /// after the last block.
    pub manifest_signature: Option<String>,
    /// The revision's thumbnails, in manifest order.
    #[serde(default)]
    pub thumbnails: Vec<Thumbnail>,
    /// The blocks on this page; empty past the end.
    pub blocks: Vec<BlockLocation>,
    /// Who uploaded this revision.
    pub signature_email: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RevisionResponse {
    revision: RevisionBlocks,
}

impl ApiClient {
    /// `GET …/files/{link}/revisions/{rev}?PageSize=…&FromBlockIndex=…`: up to
    /// `page_size` blocks from `from_index` (1-based). Use page size 1 to get a
    /// fresh link for a single block whose link expired.
    pub async fn revision_blocks(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        revision: &RevisionId,
        from_index: u32,
        page_size: u32,
    ) -> Result<RevisionBlocks, ApiError> {
        let path = format!(
            "drive/v2/volumes/{volume}/files/{link}/revisions/{revision}\
             ?PageSize={page_size}&FromBlockIndex={from_index}"
        );
        Ok(self.get::<RevisionResponse>(&path).await?.revision)
    }
}
