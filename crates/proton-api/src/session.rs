//! The tokens of a logged-in session.

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// A Proton session. Refresh tokens rotate: after a refresh the old one is dead,
/// so whoever stores the session must store the new one before using it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Session {
    /// Session ID, sent as `x-pm-uid`.
    pub uid: String,
    /// Bearer token for API calls.
    pub access_token: String,
    /// Token to get a new access token.
    pub refresh_token: String,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Tokens never go into logs.
        f.debug_struct("Session")
            .field("uid", &self.uid)
            .finish_non_exhaustive()
    }
}

/// Somewhere to keep a refreshed session before it's used.
///
/// Refresh tokens rotate: once Proton has answered a refresh the old token is
/// dead, so if the process stops before the new one is stored, the user must
/// sign in again. The client waits for [`SessionSaver::save`] before it uses
/// the new tokens.
pub trait SessionSaver: Send + Sync {
    /// Keeps `session`; the client carries on with it either way, so a failure
    /// is only worth a log line.
    fn save<'a>(
        &'a self,
        session: &'a Session,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
}

/// Someone else who renews the session, because a refresh token works only once
/// and several apps share it.
pub trait Renewer: Send + Sync {
    /// Returns a session newer than `failed`.
    fn renew<'a>(
        &'a self,
        failed: &'a Session,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Session, crate::ApiError>> + Send + 'a>>;
}
