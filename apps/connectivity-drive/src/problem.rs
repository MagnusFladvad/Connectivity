//! What can go wrong, in words for the user.

use accounts_client::Failure;
use proton_api::ApiError;
use proton_drive::DriveError;

use crate::ItemId;

/// Why something didn't work. Shown to the user as it is.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[must_use]
pub enum Problem {
    /// The name is taken in that folder.
    #[error("There is already something with that name in the folder.")]
    NameTaken {
        /// What has the name, if the service said.
        existing: Option<ItemId>,
    },
    /// The name can't be used.
    #[error("The name can't be empty or contain a slash.")]
    BadName,
    /// The item is gone.
    #[error("It is not there any more. Someone may have moved or deleted it.")]
    Gone,
    /// The item changed since it was shown.
    #[error("It changed in the meantime. Refresh and try again.")]
    Changed,
    /// The service can't be reached.
    #[error("Can't reach {0}. Check your internet connection.")]
    Offline(&'static str),
    /// The account is paused, or the user must sign in again.
    #[error("{0}")]
    Account(String),
    /// The account has no room left.
    #[error("The account has no storage left.")]
    Full,
    /// Only files can be used here.
    #[error("That works only for files.")]
    NotAFile,
    /// Only folders can be used here.
    #[error("That is not a folder.")]
    NotAFolder,
    /// A top folder can't be changed.
    #[error("The top folder can't be renamed, moved, shared or deleted.")]
    TopFolder,
    /// A document that exists only at the service.
    #[error("This document is not a file. Open it in the browser instead.")]
    OnlyInBrowser,
    /// The address isn't one.
    #[error("That is not an email address.")]
    BadEmail,
    /// The person has access or an invitation.
    #[error("{0} has been invited already.")]
    AlreadyInvited(String),
    /// Only one's own items can have a link.
    #[error("Only your own files can have a public link.")]
    NotOwner,
    /// The user stopped it.
    #[error("Cancelled.")]
    Cancelled,
    /// A file on this computer can't be used.
    #[error("Can't use the file on this computer: {0}")]
    Local(String),
    /// Anything else.
    #[error("{0}")]
    Other(String),
}

impl From<DriveError> for Problem {
    fn from(error: DriveError) -> Self {
        match error {
            DriveError::Api(error) => error.into(),
            // The scope is added where it is known, `in_scope`.
            DriveError::NameTaken { existing } => Self::NameTaken {
                existing: existing.map(|id| ItemId::new("", id.as_str())),
            },
            DriveError::OutOfSync { .. } => Self::Changed,
            DriveError::NotFound(_) => Self::Gone,
            DriveError::NotAFile => Self::NotAFile,
            DriveError::NotAFolder => Self::NotAFolder,
            DriveError::IsRoot => Self::TopFolder,
            DriveError::NotOwner => Self::NotOwner,
            DriveError::AlreadyInvited(email) => Self::AlreadyInvited(email),
            DriveError::Io(error) => Self::Local(error.to_string()),
            other => {
                let text = other.to_string();
                let mut letters = text.chars();
                let first = letters.next().map(|c| c.to_uppercase().to_string());
                Self::Other(format!(
                    "{}{}.",
                    first.unwrap_or_default(),
                    letters.as_str()
                ))
            }
        }
    }
}

impl From<ApiError> for Problem {
    fn from(error: ApiError) -> Self {
        match error {
            _ if error.is_offline() => Self::Offline("Proton"),
            _ if error.is_out_of_space() => Self::Full,
            _ if error.is_not_found() => Self::Gone,
            ApiError::Stopped(refusal) => Self::Account(refusal.to_string()),
            ApiError::LoginRequired => Self::Account(format!("{error}.")),
            ApiError::Api { message, .. } => Self::Other(format!("Proton said: {message}")),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        Self::Account(failure.to_string())
    }
}

impl From<std::io::Error> for Problem {
    fn from(error: std::io::Error) -> Self {
        Self::Local(error.to_string())
    }
}
