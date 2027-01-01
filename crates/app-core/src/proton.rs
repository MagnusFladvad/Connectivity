//! What Proton's answers mean for the user, in every app.

use proton_api::ApiError;

use crate::{Problem, sentence};

impl From<ApiError> for Problem {
    fn from(error: ApiError) -> Self {
        match error {
            _ if error.is_offline() => Self::Offline("Proton"),
            _ if error.is_out_of_space() => Self::Full,
            _ if error.is_not_found() => Self::Gone,
            ApiError::Stopped(refusal) => Self::Account(refusal.to_string()),
            ApiError::LoginRequired => Self::Account(sentence(&error)),
            // The time after the password ended meanwhile (docs/apis/proton.md).
            _ if error.needs_password() => {
                Self::Other("Proton wants your password for this. Try again to type it.".to_owned())
            }
            _ if error.is_wrong_password() => {
                Self::Other("That password is not right. Nothing was changed.".to_owned())
            }
            _ if error.is_human_check() => Self::Account(
                "Proton wants to check that you are a person. Sign in to this account again in \
                 Connectivity, where Proton asks you."
                    .to_owned(),
            ),
            ApiError::Api { message, .. } => Self::Other(format!("Proton said: {message}")),
            other => Self::Other(other.to_string()),
        }
    }
}
