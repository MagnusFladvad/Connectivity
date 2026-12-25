//! Older versions of a file.

use std::sync::Arc;
use std::time::Duration;

use proton_api::{LinkId, RevisionId};

use crate::drive::{blocking, decrypt_revision};
use crate::{Drive, DriveError, Revision};

/// How long to wait before each look at whether a version is back, in seconds:
/// half a minute in all.
const RESTORE_WAITS: [u64; 7] = [1, 1, 2, 3, 5, 8, 10];

/// One version of a file, decrypted.
#[derive(Clone, Debug)]
pub struct Version {
    /// Whether the file holds this version now.
    pub current: bool,
    /// When it was uploaded (Unix time).
    pub create_time: i64,
    /// Its size, checksum and signature.
    pub revision: Revision,
}

impl Drive {
    /// Every version of a file, newest first. To download one, put its
    /// [`Version::revision`] in the file's node. Calls: 1, plus one details
    /// call if the file isn't loaded yet.
    pub async fn versions(&self, file: &LinkId) -> Result<Vec<Version>, DriveError> {
        let keys = self.link_keys(file).await?;
        keys.file_content()?;
        let listed = self.api().file_versions(self.volume_id(), file).await?;
        let emails = listed
            .iter()
            .filter_map(|version| version.revision.signature_email.as_deref());
        self.book().resolve(self.api(), emails).await?;
        let book = Arc::clone(self.book());
        let mut versions = blocking(move || {
            Ok(listed
                .into_iter()
                .map(|version| Version {
                    current: version.current,
                    create_time: version.revision.create_time,
                    revision: decrypt_revision(&version.revision, &keys.keys.key, &book),
                })
                .collect::<Vec<_>>())
        })
        .await?;
        versions.sort_by_key(|version| std::cmp::Reverse((version.current, version.create_time)));
        Ok(versions)
    }

    /// Makes an older version the one the file holds. The version it held
    /// becomes an older version itself, so nothing is lost.
    ///
    /// Proton says yes first and does it a little later. Until then the file
    /// has its old content, and copying it can fail, so this waits for the end.
    /// Calls: 3 or more, the last ones a second or more apart.
    pub async fn restore_version(
        &self,
        file: &LinkId,
        version: &RevisionId,
    ) -> Result<(), DriveError> {
        // It may come back under its own ID or as a new version.
        let before = self.current_version(file).await?;
        if before.as_ref() == Some(version) {
            return Ok(());
        }
        self.api()
            .restore_version(self.volume_id(), file, version)
            .await?;
        for seconds in RESTORE_WAITS {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            let now = self.current_version(file).await?;
            if now.is_some() && now != before {
                return Ok(());
            }
        }
        Err(DriveError::StillRestoring)
    }

    /// The version a file holds now; none in the middle of a change.
    async fn current_version(&self, file: &LinkId) -> Result<Option<RevisionId>, DriveError> {
        let listed = self.api().file_versions(self.volume_id(), file).await?;
        let mut current = listed.into_iter().filter(|version| version.current);
        Ok(current.next().map(|version| version.revision.revision_id))
    }
}
