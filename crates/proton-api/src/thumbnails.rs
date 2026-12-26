//! Finding thumbnails.

use serde::Deserialize;

use crate::{ApiClient, ApiError, VolumeId};

/// Most thumbnails per call (Proton's JS SDK, `MAX_THUMBNAIL_IDS_PER_REQUEST`).
pub const THUMBNAILS_BATCH: usize = 30;

/// Where one encrypted thumbnail is.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ThumbnailLocation {
    /// Which thumbnail.
    #[serde(rename = "ThumbnailID")]
    pub thumbnail_id: String,
    /// Storage URL.
    #[serde(rename = "BareURL")]
    pub bare_url: String,
    /// Storage token.
    pub token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Located {
    thumbnails: Vec<ThumbnailLocation>,
}

impl ApiClient {
    /// `POST drive/volumes/{vol}/thumbnails`: where to fetch thumbnails. Those
    /// that are gone are left out. Fetch each with
    /// [`ApiClient::download_block`].
    ///
    /// # Panics
    ///
    /// If given more than [`THUMBNAILS_BATCH`] IDs (a caller bug).
    pub async fn locate_thumbnails(
        &self,
        volume: &VolumeId,
        ids: &[String],
    ) -> Result<Vec<ThumbnailLocation>, ApiError> {
        assert!(ids.len() <= THUMBNAILS_BATCH, "too many thumbnails");
        let path = format!("drive/volumes/{volume}/thumbnails");
        let body = serde_json::json!({ "ThumbnailIDs": ids });
        Ok(self.post::<Located>(&path, &body).await?.thumbnails)
    }
}
