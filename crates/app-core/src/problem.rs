//! What can go wrong in every app, in words for the user.

use accounts_client::Failure;

/// Why something didn't work. Shown to the user as it is.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[must_use]
pub enum Problem {
    /// What the user meant is gone.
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
    /// A file on this computer can't be used.
    #[error("Can't use the file on this computer: {0}")]
    Local(String),
    /// Anything else.
    #[error("{0}")]
    Other(String),
}

/// An error's text as a sentence.
#[must_use]
pub fn sentence(error: &impl ToString) -> String {
    let text = error.to_string();
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), letters.as_str())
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
