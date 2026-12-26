//! What can go wrong, in words for the user.

use accounts_client::Failure;
use proton_api::ApiError;
use proton_mail::MailError;

/// Why something didn't work. Shown to the user as it is.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[must_use]
pub enum Problem {
    /// It is gone.
    #[error("It is not there any more. Someone may have moved or deleted it.")]
    Gone,
    /// The service can't be reached.
    #[error("Can't reach {0}. Check your internet connection.")]
    Offline(&'static str),
    /// The account is paused, or the user must sign in again.
    #[error("{0}")]
    Account(String),
    /// The account has no room left.
    #[error("The account has no storage left.")]
    Full,
    /// The address isn't one.
    #[error("\"{0}\" is not an email address.")]
    BadEmail(String),
    /// Nobody would get the mail.
    #[error("Write who the mail is to first.")]
    NoRecipient,
    /// The files are too large for one mail.
    #[error("The files of a mail can be at most 25 MB together.")]
    TooLarge,
    /// Only what is in the trash, in spam or a draft is deleted for good.
    #[error("Move it to the trash first. Only then can it be deleted forever.")]
    NotInTrash,
    /// A name can't be empty.
    #[error("Write a name first.")]
    NoName,
    /// A file on this computer can't be used.
    #[error("Can't use the file on this computer: {0}")]
    Local(String),
    /// Anything else.
    #[error("{0}")]
    Other(String),
}

/// A sentence, from what programs write.
fn sentence(text: &str) -> String {
    let mut letters = text.trim_end_matches('.').chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), letters.as_str())
}

impl From<MailError> for Problem {
    fn from(error: MailError) -> Self {
        match error {
            MailError::Api(error) => error.into(),
            MailError::NoFile => Self::Gone,
            MailError::NoRecipient => Self::NoRecipient,
            MailError::BadAddress(address) => Self::BadEmail(address),
            MailError::TooLarge => Self::TooLarge,
            other => Self::Other(sentence(&other.to_string())),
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
            ApiError::LoginRequired => Self::Account(sentence(&error.to_string())),
            ApiError::Api { message, .. } => Self::Other(format!("Proton said: {message}")),
            other => Self::Other(sentence(&other.to_string())),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_are_whole_sentences() {
        let problem = Problem::from(MailError::NoAddress);
        assert_eq!(problem.to_string(), "The account can't use this address.");
        assert_eq!(sentence("done."), "Done.");
    }
}
