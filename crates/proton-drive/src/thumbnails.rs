//! Small pictures of files, made by Proton's apps when they upload.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::drive::{self, Drive};
use crate::{DriveError, Node};

impl Drive {
    /// The smallest thumbnail of a file (a JPEG or WebP picture), if it has
    /// one. Calls: 2.
    pub async fn thumbnail(&self, file: &Node) -> Result<Option<Vec<u8>>, DriveError> {
        let Some(revision) = &file.revision else {
            return Ok(None);
        };
        let smallest = revision
            .thumbnails
            .iter()
            .min_by_key(|thumbnail| thumbnail.thumbnail_type);
        let Some(thumbnail) = smallest else {
            return Ok(None);
        };
        let keys = self.link_keys(&file.link_id).await?;
        let content_key = keys.file_content()?.0.clone();
        let ids = [thumbnail.thumbnail_id.clone()];
        let located = self.api().locate_thumbnails(self.volume_id(), &ids).await?;
        let Some(place) = located.into_iter().next() else {
            return Ok(None);
        };
        let encrypted = self
            .api()
            .download_block(&place.bare_url, &place.token)
            .await?;
        if BASE64.encode(proton_crypto::block_hash(&encrypted)) != thumbnail.hash {
            return Err(DriveError::Integrity("the thumbnail's hash".to_owned()));
        }
        let signer = revision.signature_email.as_deref();
        let signers = self.book().keys(signer, &keys.keys.key);
        drive::blocking(move || {
            let opened = proton_crypto::decrypt_thumbnail(&encrypted, &content_key, &signers)?;
            if !opened.verification.is_valid() {
                tracing::warn!(verification = ?opened.verification, "a thumbnail's signature doesn't check out");
            }
            Ok(Some(opened.value))
        })
        .await
    }
}
