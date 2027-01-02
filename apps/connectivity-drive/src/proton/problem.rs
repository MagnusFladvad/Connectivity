//! What Proton's errors mean for the user.

use app_core::sentence;
use proton_api::ApiError;
use proton_drive::DriveError;

use crate::{ItemId, Problem};

impl From<DriveError> for Problem {
    fn from(error: DriveError) -> Self {
        match error {
            DriveError::Api(error) => error.into(),
            // The scope is added where it is known, `in_scope`.
            DriveError::NameTaken { existing } => Self::NameTaken {
                existing: existing.map(|id| ItemId::new("", id.as_str())),
            },
            DriveError::OutOfSync { .. } => Self::Changed,
            DriveError::NotFound(_) => Self::GONE,
            DriveError::NoDrive => Self::NoDrive,
            DriveError::NotAFile => Self::NotAFile,
            DriveError::NotAFolder => Self::NotAFolder,
            DriveError::IsRoot => Self::TopFolder,
            DriveError::NotOwner => Self::NotOwner,
            DriveError::AlreadyInvited(email) => Self::AlreadyInvited(email),
            DriveError::Io(error) => error.into(),
            other => Self::other(sentence(&other)),
        }
    }
}

impl From<ApiError> for Problem {
    fn from(error: ApiError) -> Self {
        Self::Common(error.into())
    }
}
