//! What Proton's errors mean for the user.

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
            DriveError::NotFound(_) => Self::Gone,
            DriveError::NoDrive => Self::NoDrive,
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
