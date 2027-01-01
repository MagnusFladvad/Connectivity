//! Errors from the Proton API, by what the caller can do about them.

use serde::Deserialize;

/// API response codes. Only the ones Connectivity acts on.
pub(crate) mod code {
    /// Success.
    pub const OK: i64 = 1000;
    /// Success with per-item results in `Responses`.
    pub const OK_MANY: i64 = 1001;
    /// Accepted, done later.
    pub const OK_ASYNC: i64 = 1002;
    /// Invalid requirements; on rename it means the item changed meanwhile.
    pub const INVALID_REQUIREMENTS: i64 = 2000;
    /// An item with that name already exists (`Details.ConflictLinkID`).
    pub const ALREADY_EXISTS: i64 = 2500;
    /// The item doesn't exist.
    pub const NOT_EXISTS: i64 = 2501;
    /// The item isn't in a state for this any more: a new version of a file
    /// that has a newer one, or deleting what is gone.
    pub const INCOMPATIBLE_STATE: i64 = 2511;
    /// The session's scope `locked` or `password` is over: the password is
    /// needed again.
    pub const PASSWORD_NEEDED: i64 = 9101;
    /// The address, password or code is wrong.
    pub const WRONG_PASSWORD: i64 = 8002;
    /// Proton wants to know that a person is there.
    pub const HUMAN_CHECK: i64 = 9001;
    /// Out of storage quota.
    pub const INSUFFICIENT_QUOTA: i64 = 200_001;
    /// Out of storage space.
    pub const INSUFFICIENT_SPACE: i64 = 200_002;

    /// Whether a response `Code` means success.
    pub fn is_ok(code: i64) -> bool {
        matches!(code, OK | OK_MANY | OK_ASYNC)
    }
}

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum ApiError {
    /// Proton answered with an error code.
    #[error("Proton error {code}: {message}")]
    Api {
        /// HTTP status of the response.
        status: u16,
        /// Proton's `Code`.
        code: i64,
        /// Proton's `Error` text.
        message: String,
        /// Proton's `Details`, if any.
        details: Option<serde_json::Value>,
    },
    /// An HTTP error without a Proton error body.
    #[error("HTTP {status}")]
    Http {
        /// HTTP status.
        status: u16,
    },
    /// There is no session, or it can't be renewed: the user must sign in again.
    #[error("Proton ended the session. Sign in again in Connectivity")]
    LoginRequired,
    /// The account's gate let nothing through: it is paused, or waits.
    #[error(transparent)]
    Stopped(#[from] account_guard::Refusal),
    /// No answer in time.
    #[error("Proton didn't answer in time")]
    Timeout,
    /// The network is unreachable or the connection broke.
    #[error("can't reach Proton: {0}")]
    Network(String),
    /// A response that doesn't match what Proton documents.
    #[error("unexpected response from Proton: {0}")]
    Decode(String),
}

impl ApiError {
    /// Proton's `Code`, if the server sent one.
    #[must_use]
    pub fn code(&self) -> Option<i64> {
        match self {
            Self::Api { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Whether Proton wants the password again first.
    #[must_use]
    pub fn needs_password(&self) -> bool {
        self.code() == Some(code::PASSWORD_NEEDED)
    }

    /// Whether the item doesn't exist (code 2501 or HTTP 404).
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        match self {
            Self::Api { code, status, .. } => *code == code::NOT_EXISTS || *status == 404,
            Self::Http { status } => *status == 404,
            _ => false,
        }
    }

    /// Whether a name is taken; returns the conflicting link if Proton said which.
    #[must_use]
    pub fn already_exists(&self) -> Option<Option<String>> {
        match self {
            Self::Api { code, details, .. } if *code == code::ALREADY_EXISTS => Some(
                details
                    .as_ref()
                    .and_then(|d| d.get("ConflictLinkID"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
            ),
            _ => None,
        }
    }

    /// For a new version refused because one is already being uploaded (code
    /// 2500 on `…/revisions`): that draft version and the install that made
    /// it (`ConflictDraftRevisionID`, `ConflictDraftClientUID`), as Proton's
    /// SDK reads them. `None` for any other error.
    #[must_use]
    pub fn revision_draft_conflict(&self) -> Option<(String, Option<String>)> {
        let Self::Api { code, details, .. } = self else {
            return None;
        };
        if *code != code::ALREADY_EXISTS {
            return None;
        }
        let details = details.as_ref()?;
        let draft = details.get("ConflictDraftRevisionID")?.as_str()?.to_owned();
        let client = details
            .get("ConflictDraftClientUID")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        Some((draft, client))
    }

    /// Whether the item changed since the client last saw it: a rename or move
    /// with a stale `OriginalHash`, or a new version over a stale one.
    #[must_use]
    pub fn is_out_of_sync(&self) -> bool {
        matches!(
            self.code(),
            Some(code::INVALID_REQUIREMENTS | code::INCOMPATIBLE_STATE)
        )
    }

    /// Whether the account is out of storage.
    #[must_use]
    pub fn is_out_of_space(&self) -> bool {
        matches!(
            self.code(),
            Some(code::INSUFFICIENT_QUOTA | code::INSUFFICIENT_SPACE)
        )
    }

    /// Whether the address, password or code was wrong.
    #[must_use]
    pub fn is_wrong_password(&self) -> bool {
        self.code() == Some(code::WRONG_PASSWORD)
    }

    /// Whether Proton wants to know first that a person is there.
    #[must_use]
    pub fn is_human_check(&self) -> bool {
        self.code() == Some(code::HUMAN_CHECK)
    }

    /// Proton's question whether a person is there, if that is why it refused.
    #[must_use]
    pub fn human_check(&self) -> Option<crate::HumanCheck> {
        match self {
            Self::Api {
                code: code::HUMAN_CHECK,
                details: Some(details),
                ..
            } => serde_json::from_value(details.clone()).ok(),
            _ => None,
        }
    }

    /// Whether this is a connectivity problem rather than a refusal.
    #[must_use]
    pub fn is_offline(&self) -> bool {
        matches!(self, Self::Network(_) | Self::Timeout)
    }
}

/// The error body Proton sends.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ErrorBody {
    pub code: i64,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub details: Option<serde_json::Value>,
}

/// The outcome for one link in a multi-link call (code 1001 responses).
#[derive(Debug)]
pub struct LinkResult {
    /// The link the result is about.
    pub link_id: crate::LinkId,
    /// `Ok` or the error for that link.
    pub result: Result<(), ApiError>,
}

/// One entry of `Responses` in a code-1001 answer.
#[derive(Debug, Deserialize)]
pub(crate) struct LinkResponse {
    #[serde(rename = "LinkID")]
    pub link_id: crate::LinkId,
    #[serde(rename = "Response")]
    pub response: ErrorBody,
}

impl LinkResponse {
    pub(crate) fn into_result(self, status: u16) -> LinkResult {
        let result = if code::is_ok(self.response.code) && self.response.error.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Api {
                status,
                code: self.response.code,
                message: self.response.error,
                details: self.response.details,
            })
        };
        LinkResult {
            link_id: self.link_id,
            result,
        }
    }
}
