//! Listing folders and fetching link details.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::error::LinkResponse;
use crate::{ApiClient, ApiError, LinkId, RevisionId, Role, ShareId, Thumbnail, VolumeId};

/// Most links per details call (Proton's JS SDK, `API_NODES_BATCH_SIZE`).
pub const DETAILS_BATCH: usize = 100;
/// Trashed links per trash page (Proton's C# SDK, `TrashPageSize`).
pub const TRASH_PAGE: usize = 500;

/// File or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkType {
    /// A folder.
    Folder,
    /// A file.
    File,
    /// A photo album (not used by Connectivity, but Proton can return it).
    Album,
    /// A type this client doesn't know.
    Other(u8),
}

impl Serialize for LinkType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(match self {
            Self::Folder => 1,
            Self::File => 2,
            Self::Album => 3,
            Self::Other(other) => *other,
        })
    }
}

impl<'de> Deserialize<'de> for LinkType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match u8::deserialize(deserializer)? {
            1 => Self::Folder,
            2 => Self::File,
            3 => Self::Album,
            other => Self::Other(other),
        })
    }
}

/// Where a link is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// An upload that isn't committed yet.
    Draft,
    /// Normal.
    Active,
    /// In the trash.
    Trashed,
    /// A state this client doesn't know.
    Other(u8),
}

impl Serialize for LinkState {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(match self {
            Self::Draft => 0,
            Self::Active => 1,
            Self::Trashed => 2,
            Self::Other(other) => *other,
        })
    }
}

impl<'de> Deserialize<'de> for LinkState {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match u8::deserialize(deserializer)? {
            0 => Self::Draft,
            1 => Self::Active,
            2 => Self::Trashed,
            other => Self::Other(other),
        })
    }
}

/// Fields every link has (`LinkDto`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LinkCommon {
    /// Link ID.
    #[serde(rename = "LinkID")]
    pub link_id: LinkId,
    /// File or folder.
    #[serde(rename = "Type")]
    pub link_type: LinkType,
    /// Parent folder; none for the root.
    #[serde(rename = "ParentLinkID")]
    pub parent_link_id: Option<LinkId>,
    /// Draft, active or trashed.
    pub state: LinkState,
    /// Unix time.
    pub create_time: i64,
    /// Unix time of the last change Proton saw.
    pub modify_time: i64,
    /// Unix time it was trashed, if it is.
    pub trash_time: Option<i64>,
    /// Name, encrypted to the parent's node key.
    pub name: String,
    /// HMAC of the name with the parent's hash key (hex).
    pub name_hash: Option<String>,
    /// Armored node key.
    pub node_key: String,
    /// Node key passphrase, encrypted to the parent's node key.
    pub node_passphrase: String,
    /// Signature over the passphrase.
    pub node_passphrase_signature: String,
    /// Who signed the key and passphrase.
    pub signature_email: Option<String>,
    /// Who signed the name.
    pub name_signature_email: Option<String>,
}

/// A file's current version, as included in link details.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ActiveRevision {
    /// Revision ID.
    #[serde(rename = "RevisionID")]
    pub revision_id: RevisionId,
    /// Unix time.
    pub create_time: i64,
    /// Bytes stored (encrypted).
    pub encrypted_size: u64,
    /// Signature over the block hashes.
    pub manifest_signature: Option<String>,
    /// Encrypted extended attributes: size, mtime, SHA1.
    #[serde(rename = "XAttr")]
    pub xattr: Option<String>,
    /// Who uploaded it.
    pub signature_email: Option<String>,
    /// The thumbnails Proton's apps made.
    #[serde(default)]
    pub thumbnails: Vec<Thumbnail>,
}

/// File-only fields (`FileDto`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FileDetails {
    /// The committed version; none for drafts.
    pub active_revision: Option<ActiveRevision>,
    /// Bytes stored for all revisions.
    pub total_encrypted_size: u64,
    /// Content session key, encrypted to the node key (base64).
    pub content_key_packet: String,
    /// Signature over the content session key.
    pub content_key_packet_signature: Option<String>,
    /// MIME type (Proton Docs: `application/vnd.proton.doc`).
    pub media_type: Option<String>,
}

/// Folder-only fields (`FolderDto`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FolderDetails {
    /// Key for child name hashes, encrypted to the node key.
    pub node_hash_key: Option<String>,
    /// Encrypted extended attributes.
    #[serde(rename = "XAttr")]
    pub xattr: Option<String>,
}

/// How a link is shared.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LinkSharing {
    /// Its share.
    #[serde(rename = "ShareID")]
    pub share_id: ShareId,
    /// Its public link, if it has one.
    #[serde(rename = "ShareURLID", default)]
    pub share_url_id: Option<String>,
}

/// This account's access to a link someone shares with it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LinkMembership {
    /// What this account may do.
    pub permissions: Role,
    /// Who invited it.
    pub inviter_email: Option<String>,
}

/// Everything Proton returns about one link (`FileDetailsDto` /
/// `FolderDetailsDto`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LinkDetails {
    /// Common fields.
    pub link: LinkCommon,
    /// Set for files.
    pub file: Option<FileDetails>,
    /// Set for folders.
    pub folder: Option<FolderDetails>,
    /// Set for shared links.
    #[serde(default)]
    pub sharing: Option<LinkSharing>,
    /// Set for links shared with this account.
    #[serde(default)]
    pub membership: Option<LinkMembership>,
}

/// A page of a folder's children.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Children {
    /// Child link IDs.
    #[serde(rename = "LinkIDs")]
    pub link_ids: Vec<LinkId>,
    /// Pass this to get the next page.
    #[serde(rename = "AnchorID")]
    pub anchor_id: Option<LinkId>,
    /// Whether there is a next page.
    pub more: bool,
}

/// An unfinished upload holding a name.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PendingHash {
    /// The name hash.
    pub hash: String,
    /// The draft link.
    #[serde(rename = "LinkID")]
    pub link_id: LinkId,
    /// The draft revision.
    #[serde(rename = "RevisionID")]
    pub revision_id: RevisionId,
    /// The client that started it (ours if it matches our client UID).
    #[serde(rename = "ClientUID")]
    pub client_uid: Option<String>,
}

/// Answer to `checkAvailableHashes`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AvailableHashes {
    /// Names that are free.
    pub available_hashes: Vec<String>,
    /// Names held by unfinished uploads.
    pub pending_hashes: Vec<PendingHash>,
}

#[derive(Serialize)]
struct LinkIds<'a> {
    #[serde(rename = "LinkIDs")]
    link_ids: &'a [LinkId],
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DetailsResponse {
    links: Vec<LinkDetails>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct TrashResponse {
    #[serde(rename = "TrashedLinkIDs")]
    trashed_link_ids: Vec<LinkId>,
}

/// Body of `checkAvailableHashes`.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct CheckHashes<'a> {
    hashes: &'a [String],
    #[serde(rename = "ClientUID")]
    client_uid: Option<[&'a str; 1]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct MultiResponse {
    #[serde(default)]
    pub responses: Vec<LinkResponse>,
}

impl ApiClient {
    /// `GET drive/v2/volumes/{vol}/folders/{link}/children`: one page of child IDs.
    pub async fn children(
        &self,
        volume: &VolumeId,
        folder: &LinkId,
        anchor: Option<&LinkId>,
    ) -> Result<Children, ApiError> {
        let mut path = format!("drive/v2/volumes/{volume}/folders/{folder}/children");
        if let Some(anchor) = anchor {
            write!(path, "?AnchorID={anchor}").expect("writing to a String can't fail");
        }
        self.get(&path).await
    }

    /// `POST drive/v2/volumes/{vol}/links`: details for up to [`DETAILS_BATCH`]
    /// links. Links that don't exist are left out of the answer.
    ///
    /// # Panics
    ///
    /// If given more than [`DETAILS_BATCH`] links (a caller bug).
    pub async fn link_details(
        &self,
        volume: &VolumeId,
        links: &[LinkId],
    ) -> Result<Vec<LinkDetails>, ApiError> {
        assert!(
            links.len() <= DETAILS_BATCH,
            "link_details takes at most {DETAILS_BATCH} links, got {}",
            links.len()
        );
        let path = format!("drive/v2/volumes/{volume}/links");
        Ok(self
            .post::<DetailsResponse>(&path, &LinkIds { link_ids: links })
            .await?
            .links)
    }

    /// `POST drive/v2/volumes/{vol}/links/{folder}/checkAvailableHashes`.
    pub async fn check_available_hashes(
        &self,
        volume: &VolumeId,
        folder: &LinkId,
        hashes: &[String],
        client_uid: Option<&str>,
    ) -> Result<AvailableHashes, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/links/{folder}/checkAvailableHashes");
        let body = CheckHashes {
            hashes,
            client_uid: client_uid.map(|uid| [uid]),
        };
        self.post(&path, &body).await
    }

    /// `GET drive/v2/volumes/{vol}/trash?Page=…&PageSize=…`: every link in the
    /// trash, [`TRASH_PAGE`] per call. A short page is the last, as in Proton's
    /// C# SDK (`VolumeOperations`).
    pub async fn trashed_links(&self, volume: &VolumeId) -> Result<Vec<LinkId>, ApiError> {
        let mut links = Vec::new();
        for page in 0.. {
            let path = format!("drive/v2/volumes/{volume}/trash?Page={page}&PageSize={TRASH_PAGE}");
            let ids = self.get::<TrashResponse>(&path).await?.trashed_link_ids;
            let last = ids.len() < TRASH_PAGE;
            links.extend(ids);
            if last {
                break;
            }
        }
        Ok(links)
    }

    /// Body helper for multi-link calls.
    pub(crate) fn link_ids_body(links: &[LinkId]) -> impl Serialize + '_ {
        LinkIds { link_ids: links }
    }
}
