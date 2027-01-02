//! What can go wrong, in words for the user.

use accounts_client::Failure;
use app_core::sentence;
use calendar_data::DataError;

/// Why something didn't work. Shown to the user as it is.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[must_use]
pub enum Problem {
    /// The event is gone.
    #[error("The event is not there any more. Someone may have moved or deleted it.")]
    EventGone,
    /// The calendar is gone.
    #[error("The calendar is not there any more.")]
    CalendarGone,
    /// No account has a calendar that takes events, as a new one.
    #[error("There is no calendar for events yet. Make one first.")]
    NoCalendar,
    /// The event changed since it was shown.
    #[error("The event was changed elsewhere in the meantime. Look at it again first.")]
    Changed,
    /// The calendar can't be changed.
    #[error("This calendar can only be read.")]
    ReadOnly,
    /// It ends before it starts.
    #[error("The event ends before it starts.")]
    EndsFirst,
    /// What can go wrong in every app.
    #[error(transparent)]
    Common(#[from] app_core::Problem),
}

impl Problem {
    /// Something without a kind of its own.
    pub(crate) fn other(text: impl Into<String>) -> Self {
        app_core::Problem::Other(text.into()).into()
    }

    /// A file on this computer can't be used.
    pub(crate) fn local(why: impl Into<String>) -> Self {
        app_core::Problem::Local(why.into()).into()
    }

    /// What the user typed can't be understood.
    pub(crate) fn input(what: &str, value: &str, example: &str) -> Self {
        Self::other(format!("{what}: \"{value}\" is not like {example}."))
    }
}

/// What is wrong with an assistant's argument.
impl From<String> for Problem {
    fn from(text: String) -> Self {
        Self::other(text)
    }
}

impl From<DataError> for Problem {
    fn from(error: DataError) -> Self {
        match error {
            DataError::EndsFirst => Self::EndsFirst,
            other => Self::other(sentence(&other)),
        }
    }
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        Self::Common(failure.into())
    }
}

impl From<std::io::Error> for Problem {
    fn from(error: std::io::Error) -> Self {
        Self::Common(error.into())
    }
}
