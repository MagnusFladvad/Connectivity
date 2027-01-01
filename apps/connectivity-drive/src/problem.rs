//! What can go wrong, in words for the user.

use accounts_client::Failure;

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
    /// The service makes the account's drive only when its own page is opened
    /// for the first time.
    #[error("This account has no drive yet. Open it once in the browser to set it up.")]
    NoDrive,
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
