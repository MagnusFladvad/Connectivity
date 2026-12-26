//! Calendar operation errors.

use calendar_data::DataError;
use proton_api::ApiError;
use proton_crypto::CryptoError;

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
    /// Changing it would have to tell people by email.
    #[error("other people are part of the event. Change it in Proton Calendar in the browser")]
    HasPeople,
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

impl CalendarError {
    pub(crate) fn from_event(error: ApiError) -> Self {
        if error.is_not_found() {
            Self::NoEvent
        } else {
            Self::Api(error)
        }
    }
}
