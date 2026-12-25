//! Folder creation, rename, move, trash, restore and draft removal
//!. Encrypted values come prepared from `proton-crypto`.

use serde::{Deserialize, Serialize};

use crate::error::LinkResult;
use crate::links::MultiResponse;
use crate::{ApiClient, ApiError, LinkId, VolumeId};

/// Most links per trash/restore/delete call.
pub const TRASH_BATCH: usize = 100;
/// Most links per move call. Proton's C# SDK sends 150, but Proton refuses more
/// than 100 (code 2000).
pub const MOVE_BATCH: usize = 100;

/// Body of `POST drive/v2/volumes/{vol}/folders`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct CreateFolder {
    /// Where to create it.
    #[serde(rename = "ParentLinkID")]
    pub parent_link_id: LinkId,
    /// Name encrypted to the parent key, signed.
    pub name: String,
    /// HMAC of the name with the parent's hash key (hex).
    pub hash: String,
    /// New armored node key.
    pub node_key: String,
    /// Its passphrase, encrypted to the parent key.
    pub node_passphrase: String,
    /// Detached signature over the passphrase.
    pub node_passphrase_signature: String,
    /// New hash key, encrypted to and signed by the node key.
    pub node_hash_key: String,
    /// The signing address's email.
    pub signature_address: String,
    /// Encrypted extended attributes, if any.
    #[serde(rename = "XAttr", skip_serializing_if = "Option::is_none")]
    pub xattr: Option<String>,
}

/// Body of `PUT …/links/{link}/rename`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct RenameLink {
    /// New name, encrypted with the old name's session key.
    pub name: String,
    /// New name hash. A root folder has none, as it has no siblings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// The signing address's email.
    pub name_signature_email: String,
    /// The hash the client last saw; Proton refuses (code 2000) if it changed.
    pub original_hash: Option<String>,
}

/// One link in a move.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MoveItem {
    /// The link to move.
    #[serde(rename = "LinkID")]
    pub link_id: LinkId,
    /// Name re-encrypted to the new parent key.
    pub name: String,
    /// Name hash with the new parent's hash key.
    pub hash: String,
    /// The hash the client last saw.
    pub original_hash: String,
    /// Passphrase re-encrypted to the new parent key.
    pub node_passphrase: String,
    /// New detached signature over the passphrase: only for items whose key
    /// was signed anonymously; Proton refuses it otherwise (code 2000).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_passphrase_signature: Option<String>,
}

/// Body of `PUT drive/volumes/{vol}/links/move-multiple`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MoveMultiple {
    /// Destination folder.
    #[serde(rename = "ParentLinkID")]
    pub parent_link_id: LinkId,
    /// Up to [`MOVE_BATCH`] links.
    pub links: Vec<MoveItem>,
    /// The signing address's email (names).
    pub name_signature_email: String,
    /// The signing address's email (passphrases): only for a batch of
    /// anonymously signed items, as [`MoveItem::node_passphrase_signature`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_email: Option<String>,
}

/// Body of `POST drive/volumes/{vol}/links/{link}/copy`: a copy of a single
/// file in another folder, made by Proton without any content going over.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct CopyLink {
    /// The volume the copy goes to.
    #[serde(rename = "TargetVolumeID")]
    pub target_volume_id: VolumeId,
    /// The folder the copy goes in.
    #[serde(rename = "TargetParentLinkID")]
    pub target_parent_link_id: LinkId,
    /// The copy's name, encrypted to the new parent key with the original
    /// name's session key.
    pub name: String,
    /// Its name hash with the new parent's hash key.
    pub hash: String,
    /// The key passphrase, re-encrypted to the new parent key with its
    /// session key.
    pub node_passphrase: String,
    /// The signing address's email (the name).
    pub name_signature_email: String,
    /// New detached signature over the passphrase: only for a file whose key
    /// was signed anonymously.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_passphrase_signature: Option<String>,
    /// The signing address's email (the passphrase): only with the signature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_email: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FolderCreated {
    folder: NewId,
}

#[derive(Deserialize)]
struct NewId {
    #[serde(rename = "ID")]
    id: LinkId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LinkCopied {
    #[serde(rename = "LinkID")]
    link_id: LinkId,
}

#[derive(Deserialize)]
struct Empty {}

impl ApiClient {
    /// `POST drive/v2/volumes/{vol}/folders`: returns the new folder's ID.
    /// A taken name fails with code 2500 ([`ApiError::already_exists`]).
    pub async fn create_folder(
        &self,
        volume: &VolumeId,
        folder: &CreateFolder,
    ) -> Result<LinkId, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/folders");
        Ok(self.post::<FolderCreated>(&path, folder).await?.folder.id)
    }

    /// `PUT drive/v2/volumes/{vol}/links/{link}/rename`.
    pub async fn rename_link(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        rename: &RenameLink,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/volumes/{volume}/links/{link}/rename");
        let _: Empty = self.put(&path, rename).await?;
        Ok(())
    }

    /// `PUT drive/volumes/{vol}/links/move-multiple`: per-link results.
    ///
    /// # Panics
    ///
    /// If given more than [`MOVE_BATCH`] links (a caller bug).
    pub async fn move_links(
        &self,
        volume: &VolumeId,
        moves: &MoveMultiple,
    ) -> Result<Vec<LinkResult>, ApiError> {
        assert!(
            moves.links.len() <= MOVE_BATCH,
            "move_links takes at most {MOVE_BATCH} links, got {}",
            moves.links.len()
        );
        let path = format!("drive/volumes/{volume}/links/move-multiple");
        let response: MultiResponse = self.put(&path, moves).await?;
        Ok(per_link(response))
    }

    /// `POST drive/volumes/{vol}/links/{link}/copy`: copies a file into a
    /// folder on Proton and returns the copy's ID. A taken name fails with
    /// code 2500 ([`ApiError::already_exists`]).
    pub async fn copy_link(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        copy: &CopyLink,
    ) -> Result<LinkId, ApiError> {
        let path = format!("drive/volumes/{volume}/links/{link}/copy");
        Ok(self.post::<LinkCopied>(&path, copy).await?.link_id)
    }

    /// `POST drive/v2/volumes/{vol}/trash_multiple`: moves links to Proton's
    /// trash (the same call as the web app's "Move to trash").
    pub async fn trash_links(
        &self,
        volume: &VolumeId,
        links: &[LinkId],
    ) -> Result<Vec<LinkResult>, ApiError> {
        self.multi(
            &format!("drive/v2/volumes/{volume}/trash_multiple"),
            links,
            Verb::Post,
        )
        .await
    }

    /// `PUT drive/v2/volumes/{vol}/trash/restore_multiple`.
    pub async fn restore_links(
        &self,
        volume: &VolumeId,
        links: &[LinkId],
    ) -> Result<Vec<LinkResult>, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/trash/restore_multiple");
        self.multi(&path, links, Verb::Put).await
    }

    /// `POST drive/v2/volumes/{vol}/delete_multiple`: removes **draft** files
    /// only (an upload that never finished). Never used on active items.
    pub async fn delete_drafts(
        &self,
        volume: &VolumeId,
        drafts: &[LinkId],
    ) -> Result<Vec<LinkResult>, ApiError> {
        self.multi(
            &format!("drive/v2/volumes/{volume}/delete_multiple"),
            drafts,
            Verb::Post,
        )
        .await
    }

    /// `POST …/trash/delete_multiple`: deletes items in the trash for good.
    /// Nothing brings them back. At most [`TRASH_BATCH`] per call.
    ///
    /// # Panics
    ///
    /// If more than [`TRASH_BATCH`] links are given.
    pub async fn delete_trashed_links(
        &self,
        volume: &VolumeId,
        links: &[LinkId],
    ) -> Result<Vec<LinkResult>, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/trash/delete_multiple");
        self.multi(&path, links, Verb::Post).await
    }

    async fn multi(
        &self,
        path: &str,
        links: &[LinkId],
        verb: Verb,
    ) -> Result<Vec<LinkResult>, ApiError> {
        assert!(
            links.len() <= TRASH_BATCH,
            "at most {TRASH_BATCH} links per call, got {}",
            links.len()
        );
        let body = Self::link_ids_body(links);
        let response: MultiResponse = match verb {
            Verb::Post => self.post(path, &body).await?,
            Verb::Put => self.put(path, &body).await?,
        };
        Ok(per_link(response))
    }
}

#[derive(Clone, Copy)]
enum Verb {
    Post,
    Put,
}

fn per_link(response: MultiResponse) -> Vec<LinkResult> {
    // Per-item failures come with code 1001 and HTTP 200.
    response
        .responses
        .into_iter()
        .map(|r| r.into_result(200))
        .collect()
}
