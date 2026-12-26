//! A file's older versions ("revisions").

use serde::Deserialize;

use crate::client::{Auth, Body};
use crate::{ActiveRevision, ApiClient, ApiError, LinkId, RevisionId, Thumbnail, VolumeId};

/// The state Proton gives the version a file has now.
const ACTIVE: u8 = 1;
/// The state of a version that was replaced.
const REPLACED: u8 = 2;

/// One version of a file.
#[derive(Clone, Debug)]
pub struct FileVersion {
    /// Whether this is what the file holds now.
    pub current: bool,
    /// The version itself, in the form the link details use.
    pub revision: ActiveRevision,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listed {
    #[serde(rename = "ID")]
    id: RevisionId,
    state: u8,
    create_time: i64,
    size: u64,
    manifest_signature: Option<String>,
    #[serde(rename = "XAttr")]
    xattr: Option<String>,
    signature_email: Option<String>,
    #[serde(default)]
    thumbnails: Vec<Thumbnail>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedVersions {
    revisions: Vec<Listed>,
}

#[derive(Deserialize)]
struct Empty {}

impl ApiClient {
    /// `GET …/files/{link}/revisions`: every finished version of a file, as
    /// Proton orders them. Unfinished uploads are left out.
    pub async fn file_versions(
        &self,
        volume: &VolumeId,
        link: &LinkId,
    ) -> Result<Vec<FileVersion>, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files/{link}/revisions");
        let listed: ListedVersions = self.get(&path).await?;
        Ok(listed
            .revisions
            .into_iter()
            .filter(|version| matches!(version.state, ACTIVE | REPLACED))
            .map(|version| FileVersion {
                current: version.state == ACTIVE,
                revision: ActiveRevision {
                    revision_id: version.id,
                    create_time: version.create_time,
                    encrypted_size: version.size,
                    manifest_signature: version.manifest_signature,
                    xattr: version.xattr,
                    signature_email: version.signature_email,
                    thumbnails: version.thumbnails,
                },
            })
            .collect())
    }

    /// `POST …/files/{link}/revisions/{rev}/restore`: makes an older version
    /// the current one. Proton may answer before the change is finished.
    pub async fn restore_version(
        &self,
        volume: &VolumeId,
        link: &LinkId,
        version: &RevisionId,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/volumes/{volume}/files/{link}/revisions/{version}/restore");
        let _: Empty = self
            .call(reqwest::Method::POST, &path, Body::Empty, Auth::Session)
            .await?;
        Ok(())
    }
}
