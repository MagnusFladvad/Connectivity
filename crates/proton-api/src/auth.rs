//! Signing in through the browser, and signing out (docs/apis/proton.md).

use reqwest::Method;
use serde::Deserialize;

use crate::client::{Auth, Body};
use crate::{ApiClient, ApiError};

/// Answer to `GET auth/v4/sessions/forks`: a sign-in that the user finishes
/// in the browser.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SessionFork {
    /// What the client polls with.
    pub selector: String,
    /// What the sign-in page is given.
    pub user_code: String,
}

/// A session the user approved in the browser.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ForkedSession {
    /// Session ID.
    #[serde(rename = "UID")]
    pub uid: String,
    /// Bearer token.
    pub access_token: String,
    /// Refresh token.
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// The key password, encrypted to the client's fork key (base64).
    pub payload: String,
}

impl std::fmt::Debug for ForkedSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForkedSession")
            .field("uid", &self.uid)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Empty {}

impl ApiClient {
    /// `GET auth/v4/sessions/forks`: starts a sign-in in the browser (no
    /// session needed).
    pub async fn session_fork_init(&self) -> Result<SessionFork, ApiError> {
        self.call(
            Method::GET,
            "auth/v4/sessions/forks",
            Body::Empty,
            Auth::None,
        )
        .await
    }

    /// `GET auth/v4/sessions/forks/{selector}`: the session, once the user
    /// approved it in the browser; `None` while they haven't (HTTP 422).
    pub async fn session_fork_status(
        &self,
        selector: &str,
    ) -> Result<Option<ForkedSession>, ApiError> {
        let selector = encode_uri_component(selector);
        let path = format!("auth/v4/sessions/forks/{selector}");
        match self.call(Method::GET, &path, Body::Empty, Auth::None).await {
            Ok(forked) => Ok(Some(forked)),
            Err(ApiError::Api { status: 422, .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// `DELETE auth/v4`: ends the session on Proton's side, then forgets it.
    pub async fn logout(&self) -> Result<(), ApiError> {
        let result: Result<Empty, ApiError> = self.delete("auth/v4").await;
        self.set_session(None);
        result.map(|_| ())
    }
}

/// Percent-encodes like JavaScript's `encodeURIComponent`, which Proton's clients
/// use for selectors and the browser sign-in link.
#[must_use]
pub fn encode_uri_component(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02x}")
            }
        })
        .collect()
}
