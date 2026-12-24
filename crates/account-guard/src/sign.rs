//! What an answer from a service says about how it sees the account.

use serde::{Deserialize, Serialize};

/// Why an account was stopped or waits. The words shown to the user are here
/// and nowhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The service asked for fewer calls.
    TooManyCalls,
    /// It kept asking, several times in a row.
    KeptAskingToWait,
    /// The service shut the account or the network out for a while.
    Blocked,
    /// The service wants to know that a person is there.
    HumanCheck,
    /// The service wants this device confirmed.
    DeviceCheck,
    /// The account is disabled.
    Disabled,
    /// The account is restricted.
    Restricted,
    /// The service refuses this version of the app.
    AppRefused,
    /// Several refusals in a row that the app does not know.
    UnknownRefusals,
    /// Many server errors in a row.
    ServerErrors,
    /// The session ended.
    SignedOut,
    /// The user paused the account.
    ByUser,
}

impl Reason {
    /// A sentence for the user, about `service` (such as "Proton").
    #[must_use]
    pub fn text(self, service: &str) -> String {
        match self {
            Self::TooManyCalls => format!("{service} asked for fewer calls."),
            Self::KeptAskingToWait => {
                format!("{service} asked for fewer calls several times in a row.")
            }
            Self::Blocked => format!("{service} has blocked calls from here for a while."),
            Self::HumanCheck => format!("{service} wants to check that you are a person."),
            Self::DeviceCheck => format!("{service} wants you to confirm this device."),
            Self::Disabled => format!("{service} says that the account is disabled."),
            Self::Restricted => format!("{service} says that the account is restricted."),
            Self::AppRefused => {
                format!("{service} no longer accepts this version. Update Connectivity.")
            }
            Self::UnknownRefusals => {
                format!("{service} refused several calls in a row without a known reason.")
            }
            Self::ServerErrors => format!("{service} has problems at the moment."),
            Self::SignedOut => format!("{service} ended the session."),
            Self::ByUser => "You paused the account.".to_owned(),
        }
    }
}

/// What one answer means for the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sign {
    /// The call went through.
    Fine,
    /// An ordinary refusal, such as a taken name. It says nothing about blocks.
    Ordinary,
    /// The service wants fewer calls, for this many seconds if it said so.
    Wait(Option<u64>),
    /// A server error.
    ServerError,
    /// A refusal the client does not recognise.
    Unknown,
    /// The session is over, and renewing it was refused.
    SignInAgain,
    /// Stop the account.
    Stop(Reason),
    /// Stop every account at the service: the sign points to the network.
    StopService(Reason),
    /// No answer came (offline, a timeout, or the call was given up).
    NoAnswer,
}

/// An answer, with only what may be written down: never tokens, addresses or
/// content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// What it means.
    pub sign: Sign,
    /// HTTP status, if there was one.
    #[serde(default)]
    pub status: Option<u16>,
    /// The service's own code, if it sent one.
    #[serde(default)]
    pub code: Option<i64>,
}

impl Answer {
    /// An answer with nothing but its meaning.
    #[must_use]
    pub fn new(sign: Sign) -> Self {
        Self {
            sign,
            status: None,
            code: None,
        }
    }
}

/// The kind of call from a path, without IDs or the query, so it can be written
/// down: `drive/v2/volumes/AbC==/links?x=1` becomes `drive/v2/volumes/…/links`.
#[must_use]
pub fn call_label(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    path.split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| if is_word(segment) { segment } else { "…" })
        .collect::<Vec<_>>()
        .join("/")
}

/// A fixed part of a path: lowercase words and versions such as `v4`.
fn is_word(segment: &str) -> bool {
    let version = segment
        .strip_prefix('v')
        .is_some_and(|rest| rest.len() == 1 && rest.bytes().all(|b| b.is_ascii_digit()));
    version
        || (segment.len() <= 24
            && segment
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-' || b == b'_'))
}
