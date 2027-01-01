//! Calendar operation errors.

use calendar_data::DataError;
use proton_api::ApiError;
use proton_auth::AuthError;
use proton_crypto::CryptoError;
use proton_mail::MailError;

/// Why a calendar operation failed.
#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum CalendarError {
    /// The API call failed.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// Decryption or encryption failed.
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// The event makes no sense.
    #[error(transparent)]
    Data(#[from] DataError),
    /// The account has no such calendar (any more).
    #[error("the calendar doesn't exist")]
    NoCalendar,
    /// The calendar has no such event (any more).
    #[error("the event doesn't exist")]
    NoEvent,
    /// The calendar's keys can't be used, such as after a password reset.
    #[error("the calendar can't be opened. Open Proton Calendar in the browser to repair it")]
    Inactive,
    /// Only its owner, or Proton, changes the calendar.
    #[error("the calendar can only be read")]
    ReadOnly,
    /// Someone else invites, and only they can change it.
    #[error("only who invited can change the event")]
    NotHost,
    /// Proton has no way to tell people about such a change.
    #[error(
        "an event with other people can be changed for this date or for all dates, \
         not for this and later ones"
    )]
    NotOnlyLater,
    /// The user isn't invited to it.
    #[error("you are not invited to this event")]
    NotInvited,
    /// A mail to the people of the event wasn't sent. Nothing was changed.
    #[error("the people of the event can't be told, so nothing was changed: {0}")]
    Mail(#[source] MailError),
    /// The event is there, but its people don't know.
    #[error("the event is saved, but nobody was invited. Add the people again. {0}")]
    NobodyInvited(Box<CalendarError>),
    /// People got emails about a change that Proton didn't take.
    #[error("people were told by email, but the change was not saved. Try again. {0}")]
    ToldOnly(Box<CalendarError>),
    /// The event can't be read, so a change would lose what it says.
    #[error("the event can't be read: {0}")]
    Unreadable(String),
    /// The event isn't as the user saw it.
    #[error("the event was changed elsewhere meanwhile. Look at it again first")]
    Changed,
    /// Proton takes no more than this.
    #[error("{0}")]
    Limit(String),
    /// A repeat of an event can't leave the others.
    #[error("only a whole event can move to another calendar, not some of its repeats")]
    PartOfSeries,
    /// A move stopped before all of the event was in the new calendar.
    #[error(
        "only a part of the event was copied to the new calendar. \
         The first one is still there as it was. {0}"
    )]
    MovedPartly(Box<CalendarError>),
    /// A move stopped before the event was gone from the old calendar.
    #[error("the event is in the new calendar, but the first one is still there. {0}")]
    StillThere(Box<CalendarError>),
    /// The password could not be proved.
    #[error("{0}")]
    Password(AuthError),
    /// Some of several changes failed.
    #[error("{done} of {all} changes were made, then: {reason}")]
    Partly {
        /// How many were made.
        done: usize,
        /// Of how many.
        all: usize,
        /// Why the first of the others failed.
        reason: Box<ApiError>,
    },
}

impl From<AuthError> for CalendarError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::Api(error) => Self::Api(error),
            error => Self::Password(error),
        }
    }
}

impl From<MailError> for CalendarError {
    fn from(error: MailError) -> Self {
        match error {
            MailError::Api(error) => Self::Api(error),
            error => Self::Mail(error),
        }
    }
}

impl CalendarError {
    pub(crate) fn from_event(error: ApiError) -> Self {
        if error.is_not_found() {
            Self::NoEvent
        } else {
            Self::Api(error)
        }
    }
}
