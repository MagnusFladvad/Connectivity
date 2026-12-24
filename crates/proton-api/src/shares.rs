//! The "My files" share and the volume.

use serde::Deserialize;

use crate::links::LinkDetails;
use crate::{AddressId, ApiClient, ApiError, ShareId, VolumeId};

/// The My files share's key material.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MyFilesShare {
    /// Share ID.
    #[serde(rename = "ShareID")]
    pub share_id: ShareId,
    /// Who created the share; their keys verify `passphrase_signature`.
    pub creator_email: String,
    /// Armored share key.
    pub key: String,
    /// Share key passphrase, encrypted to the address key.
    pub passphrase: String,
    /// Signature over the passphrase.
    pub passphrase_signature: String,
    /// The address whose keys decrypt the share and sign every change.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct VolumeRef {
    #[serde(rename = "VolumeID")]
    volume_id: VolumeId,
}

/// Answer to `GET drive/v2/shares/my-files`: volume, share key and root folder.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MyFiles {
    #[serde(rename = "Volume")]
    volume: VolumeRef,
    /// The share and its key.
    pub share: MyFilesShare,
    /// The root folder, with its keys.
    pub link: LinkDetails,
}

impl MyFiles {
    /// The main volume.
    #[must_use]
    pub fn volume_id(&self) -> &VolumeId {
        &self.volume.volume_id
    }
}

/// Answer to `GET drive/volumes/{vol}`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Volume {
    /// Volume ID.
    #[serde(rename = "VolumeID")]
    pub volume_id: VolumeId,
    /// Bytes used.
    pub used_space: u64,
    /// Bytes available in total, if limited.
    pub max_space: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct VolumeResponse {
    volume: Volume,
}

impl ApiClient {
    /// `GET drive/v2/shares/my-files`: one call for volume, share and root.
    pub async fn my_files(&self) -> Result<MyFiles, ApiError> {
        self.get("drive/v2/shares/my-files").await
    }

    /// `GET drive/volumes/{vol}`: storage used and available.
    pub async fn volume(&self, volume: &VolumeId) -> Result<Volume, ApiError> {
        Ok(self
            .get::<VolumeResponse>(&format!("drive/volumes/{volume}"))
            .await?
            .volume)
    }
}
