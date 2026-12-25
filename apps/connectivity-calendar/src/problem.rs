//! What can go wrong, in words for the user.

use accounts_client::Failure;
use calendar_data::DataError;
use proton_api::ApiError;
use proton_calendar::CalendarError;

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
    /// The event changed since it was shown.
    #[error("The event was changed elsewhere in the meantime. Look at it again first.")]
    Changed,
    /// The calendar can't be changed.
    #[error("This calendar can only be read.")]
    ReadOnly,
    /// A change would have to tell people by email.
    #[error(
        "Other people are part of this event. Change it in the browser, which also tells them."
    )]
    HasPeople,
    /// It ends before it starts.
    #[error("The event ends before it starts.")]
    EndsFirst,
    /// The service can't be reached.
    #[error("Can't reach {0}. Check your internet connection.")]
    Offline(&'static str),
    /// The account is paused, or the user must sign in again.
    #[error("{0}")]
    Account(String),
    /// A file on this computer can't be used.
    #[error("Can't use the file on this computer: {0}")]
    Local(String),
    /// Anything else.
    #[error("{0}")]
    Other(String),
}

impl Problem {
    /// What the user typed can't be understood.
    pub(crate) fn input(what: &str, value: &str, example: &str) -> Self {
        Self::Other(format!("{what}: \"{value}\" is not like {example}."))
    }
}

/// An error's text as a sentence.
fn sentence(error: &impl ToString) -> String {
    let text = error.to_string();
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), letters.as_str())
}

impl From<CalendarError> for Problem {
    fn from(error: CalendarError) -> Self {
        match error {
            CalendarError::Api(error) => error.into(),
            CalendarError::Data(error) => error.into(),
            CalendarError::NoCalendar => Self::CalendarGone,
            CalendarError::NoEvent => Self::EventGone,
            CalendarError::ReadOnly => Self::ReadOnly,
            CalendarError::HasPeople => Self::HasPeople,
            CalendarError::Changed => Self::Changed,
            CalendarError::Partly { done, all, reason } => Self::Other(format!(
                "{done} of {all} changes were made. Then: {}",
                Self::from(*reason)
            )),
            other => Self::Other(sentence(&other)),
        }
    }
}

impl From<DataError> for Problem {
    fn from(error: DataError) -> Self {
        match error {
            DataError::EndsFirst => Self::EndsFirst,
            other => Self::Other(sentence(&other)),
        }
    }
}

impl From<ApiError> for Problem {
    fn from(error: ApiError) -> Self {
        match error {
            _ if error.is_offline() => Self::Offline("Proton"),
            ApiError::Stopped(refusal) => Self::Account(refusal.to_string()),
            ApiError::LoginRequired => Self::Account(sentence(&error)),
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
