//! Drive operation errors.

use proton_api::{ApiError, LinkId};
use proton_crypto::CryptoError;

/// [`DriveError::is_worth_retrying`] for a bare API error.
pub(crate) fn api_error_worth_retrying(error: &ApiError) -> bool {
    !(error.is_offline() || matches!(error, ApiError::LoginRequired | ApiError::Stopped(_)))
}

/// Why a Drive operation failed.
#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum DriveError {
    /// The API call failed.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// Decryption or encryption failed.
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// The name is taken in that folder (by `existing`, if Proton said).
    #[error("an item with that name already exists")]
    NameTaken {
        /// The item that holds the name.
        existing: Option<LinkId>,
    },
    /// An unfinished upload, usually of another install, holds the name of a
    /// new file, or the file for a new version, until it finishes or is given
    /// up. Tried again later; never a reason to rename anything.
    #[error("an unfinished upload is in the way, perhaps from another device")]
    VersionInProgress,
    /// Proton agreed to bring back an older version, but hasn't done it yet.
    #[error("Proton is still restoring the version, which can take a few minutes")]
    StillRestoring,
    /// The item changed on Proton since it was read; read it again first.
    /// (Proton's code 2000 also covers other unmet requirements, so its own
    /// message is kept.)
    #[error("the item changed on Proton meanwhile (Proton said: {message})")]
    OutOfSync {
        /// Proton's message.
        message: String,
    },
    /// The item isn't a folder.
    #[error("not a folder")]
    NotAFolder,
    /// The item isn't a file.
    #[error("not a file")]
    NotAFile,
    /// The keys of a folder aren't loaded (list or load it first).
    #[error("the keys of {0} aren't loaded")]
    KeysNotLoaded(LinkId),
    /// Downloaded content doesn't match what Proton says it should be.
    #[error("the file's content doesn't check out: {0}")]
    Integrity(String),
    /// Proton left the link out of its answer: it doesn't exist (any more).
    #[error("{0} doesn't exist on Proton")]
    NotFound(LinkId),
    /// The account has no drive. Proton makes it when its own Drive is opened
    /// for the first time.
    #[error("the account has no drive yet")]
    NoDrive,
    /// A link type Connectivity doesn't handle (photo albums, unknown types).
    #[error("an item type Connectivity doesn't handle")]
    Unsupported,
    /// The root folder can't be renamed or moved.
    #[error("the root folder can't be renamed or moved")]
    IsRoot,
    /// Only items in one's own drive can have a public link.
    #[error("only your own files can have a public link")]
    NotOwner,
    /// The person has access or an invitation already.
    #[error("{0} was invited already")]
    AlreadyInvited(String),
    /// A folder can't go into itself or a folder inside it.
    #[error("a folder can't be moved into itself")]
    IntoItself,
    /// Reading the content to upload, or writing a download, failed.
    #[error("can't read or write the file: {0}")]
    Io(#[from] std::io::Error),
    /// The share's address isn't one of the account's unlocked addresses.
    #[error("the drive's address key isn't available")]
    NoSigningKey,
}

impl DriveError {
    /// Whether doing the same again could help: not when offline, logged out or
    /// throttled, which stop every transfer and are retried as a whole later.
    pub(crate) fn is_worth_retrying(&self) -> bool {
        match self {
            Self::Api(error) => api_error_worth_retrying(error),
            Self::Integrity(_) | Self::Crypto(_) => true,
            _ => false,
        }
    }

    /// Maps the answer to opening "My files".
    pub(crate) fn from_opening(error: ApiError) -> Self {
        if error.is_not_found() {
            Self::NoDrive
        } else {
            Self::Api(error)
        }
    }

    /// Maps name collisions and stale hashes to their own variants.
    pub(crate) fn from_api(error: ApiError) -> Self {
        if error.revision_draft_conflict().is_some() {
            return Self::VersionInProgress;
        }
        if let Some(existing) = error.already_exists() {
            return Self::NameTaken {
                existing: existing.map(LinkId::new),
            };
        }
        if error.is_out_of_sync() {
            let message = match &error {
                ApiError::Api { message, .. } => message.clone(),
                other => other.to_string(),
            };
            return Self::OutOfSync { message };
        }
        Self::Api(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Proton answers for an account whose Drive was never opened
    /// (`docs/test-results.md`), and another refusal.
    #[test]
    fn an_account_without_a_drive_is_told_from_other_refusals() {
        let refused = |status, code| ApiError::Api {
            status,
            code,
            message: "Volume not found".to_owned(),
            details: None,
        };
        let of = |error| DriveError::from_opening(error);
        assert!(matches!(of(refused(422, 2501)), DriveError::NoDrive));
        assert!(matches!(of(refused(422, 2000)), DriveError::Api(_)));
        assert!(matches!(of(ApiError::Timeout), DriveError::Api(_)));
    }
}
