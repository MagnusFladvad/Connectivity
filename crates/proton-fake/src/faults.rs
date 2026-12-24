//! Failures a test can make the fake produce.

/// One failure, applied to the next request whose path contains `path`.
#[derive(Clone, Debug)]
pub enum Fault {
    /// HTTP 429, with or without `Retry-After` (seconds).
    RateLimit {
        /// Path substring to match.
        path: String,
        /// `Retry-After` value.
        retry_after: Option<u64>,
    },
    /// HTTP 500.
    ServerError {
        /// Path substring to match.
        path: String,
    },
    /// A Proton error response.
    ApiError {
        /// Path substring to match.
        path: String,
        /// HTTP status.
        status: u16,
        /// Proton `Code`.
        code: i64,
    },
    /// Answer only after a delay (for timeouts).
    Delay {
        /// Path substring to match.
        path: String,
        /// Delay in milliseconds.
        millis: u64,
    },
    /// The request is applied, then the connection breaks halfway through
    /// the answer.
    LoseAnswer {
        /// HTTP method to match (`PUT`, `POST`, …).
        method: String,
        /// Path substring to match.
        path: String,
    },
    /// HTTP 200 with a body that isn't JSON; nothing is applied.
    BadJson {
        /// Path substring to match.
        path: String,
    },
    /// HTTP 302 to `location`; nothing is applied (Proton never redirects).
    Redirect {
        /// Path substring to match.
        path: String,
        /// Where it points.
        location: String,
    },
}

impl Fault {
    pub(crate) fn path(&self) -> &str {
        match self {
            Self::RateLimit { path, .. }
            | Self::ServerError { path }
            | Self::ApiError { path, .. }
            | Self::Delay { path, .. }
            | Self::LoseAnswer { path, .. }
            | Self::BadJson { path }
            | Self::Redirect { path, .. } => path,
        }
    }

    pub(crate) fn method(&self) -> Option<&str> {
        match self {
            Self::LoseAnswer { method, .. } => Some(method),
            _ => None,
        }
    }
}
