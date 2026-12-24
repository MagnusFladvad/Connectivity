//! Block transfers to and from Proton's storage servers.

use bytes::Bytes;
use reqwest::Method;
use serde::Deserialize;

use crate::{ApiClient, ApiError};

/// An upload link for one block, from `POST drive/blocks`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct StorageTarget {
    /// Which block it's for (1-based).
    pub index: u32,
    /// Storage URL.
    #[serde(rename = "BareURL")]
    pub bare_url: String,
    /// Storage token.
    pub token: String,
}

impl ApiClient {
    /// Uploads one encrypted block (multipart field `Block`).
    pub async fn upload_block(&self, target: &StorageTarget, block: Bytes) -> Result<(), ApiError> {
        self.storage(Method::POST, &target.bare_url, &target.token, Some(block))
            .await?;
        Ok(())
    }

    /// Downloads one encrypted block.
    pub async fn download_block(&self, bare_url: &str, token: &str) -> Result<Bytes, ApiError> {
        self.storage(Method::GET, bare_url, token, None).await
    }
}
