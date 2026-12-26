//! Signing in through the browser or with the password, and signing out (docs/apis/proton.md).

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
    /// The key password, encrypted to the client's fork key (base64). Only if
    /// the one who approved sent it.
    #[serde(default)]
    pub payload: Option<String>,
}

impl std::fmt::Debug for ForkedSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForkedSession")
            .field("uid", &self.uid)
            .finish_non_exhaustive()
    }
}

/// Answer to `POST auth/v4/info`: what a password proof is made from.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PasswordQuestion {
    /// How the password is hashed.
    pub version: u8,
    /// The modulus, signed by Proton.
    pub modulus: String,
    /// The server's half of the exchange (base64).
    pub server_ephemeral: String,
    /// The password's salt (base64).
    pub salt: String,
    /// Which exchange the proof belongs to.
    #[serde(rename = "SRPSession")]
    pub srp_session: String,
}

/// Answer to `POST auth/v4`: a session, once the password proof was accepted.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PasswordSession {
    /// Session ID.
    #[serde(rename = "UID")]
    pub uid: String,
    /// Bearer token.
    pub access_token: String,
    /// Refresh token.
    pub refresh_token: String,
    /// Shows that the server knows the password's verifier (base64).
    pub server_proof: String,
    /// What the session may do, separated by spaces.
    #[serde(default)]
    pub scope: String,
    /// The second step, if the account has one.
    #[serde(rename = "2FA", default)]
    pub second_step: SecondStep,
    /// 2 if a second password opens the keys.
    #[serde(default)]
    pub password_mode: u8,
}

impl std::fmt::Debug for PasswordSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordSession")
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

/// Whether a sign-in needs a second step, as go-proton-api's `TwoFAStatus`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SecondStep {
    /// 0 for none, else which kinds the account has.
    #[serde(default)]
    pub enabled: u8,
}

impl SecondStep {
    /// Whether there is one.
    #[must_use]
    pub fn is_needed(self) -> bool {
        self.enabled != 0
    }

    /// Whether a code from an authenticator app will do. The other kind is a
    /// security key.
    #[must_use]
    pub fn takes_code(self) -> bool {
        self.enabled & 1 != 0
    }
}

/// Proton's question whether a person is there (code 9001). The user answers
/// it on [Proton's own page](HumanCheck::url), and the call is then sent again
/// with it.
#[derive(Clone, Deserialize, PartialEq, Eq)]
pub struct HumanCheck {
    /// Ways to answer, such as `captcha`.
    #[serde(rename = "HumanVerificationMethods")]
    pub methods: Vec<String>,
    /// Which question it is.
    #[serde(rename = "HumanVerificationToken")]
    pub token: String,
}

impl std::fmt::Debug for HumanCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HumanCheck")
            .field("methods", &self.methods)
            .finish_non_exhaustive()
    }
}

impl HumanCheck {
    /// The page where the user answers it.
    #[must_use]
    pub fn url(&self) -> String {
        format!(
            "https://verify.proton.me/?methods={}&token={}",
            encode_uri_component(&self.methods.join(",")),
            encode_uri_component(&self.token)
        )
    }
}

#[derive(Deserialize)]
struct Empty {}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Scopes {
    scopes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ServerProof {
    server_proof: String,
}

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

    /// `POST auth/v4/sessions/forks`: approves a sign-in that another client
    /// began, as Proton's page does. It gets a session of its own, which may
    /// only do what Proton allows `client_id`, and which goes on when this one
    /// ends.
    pub async fn session_fork_approve(
        &self,
        user_code: &str,
        client_id: &str,
    ) -> Result<(), ApiError> {
        let body = serde_json::json!({
            "ChildClientID": client_id,
            "Independent": 1,
            "UserCode": user_code,
        });
        let _: Empty = self.post("auth/v4/sessions/forks", &body).await?;
        Ok(())
    }

    /// `POST auth/v4/info`: asks what to prove the password with. Never retried.
    /// If there is a session, the question belongs to it, as in Proton's web page.
    pub async fn password_question(&self, username: &str) -> Result<PasswordQuestion, ApiError> {
        let body = Body::json(&serde_json::json!({ "Username": username }))?;
        let auth = if self.session().is_some() {
            Auth::SecondStep
        } else {
            Auth::Password
        };
        self.call(Method::POST, "auth/v4/info", body, auth).await
    }

    /// `GET core/v4/auth/scopes`: what the session may do now.
    pub async fn scopes(&self) -> Result<Vec<String>, ApiError> {
        let answer: Scopes = self.get("core/v4/auth/scopes").await?;
        Ok(answer.scopes)
    }

    /// `PUT core/v4/users/unlock`: proves the password again, for the scope
    /// `locked`. Returns the server's proof (base64). Never retried.
    pub async fn password_again(
        &self,
        srp_session: &str,
        client_ephemeral: &str,
        client_proof: &str,
    ) -> Result<String, ApiError> {
        let body = Body::json(&serde_json::json!({
            "ClientEphemeral": client_ephemeral,
            "ClientProof": client_proof,
            "SRPSession": srp_session,
        }))?;
        let answer: ServerProof = self
            .call(Method::PUT, "core/v4/users/unlock", body, Auth::SecondStep)
            .await?;
        Ok(answer.server_proof)
    }

    /// `PUT core/v4/users/lock`: gives the scope `locked` back.
    pub async fn give_back_locked(&self) -> Result<(), ApiError> {
        let _: Empty = self
            .put("core/v4/users/lock", &serde_json::json!({}))
            .await?;
        Ok(())
    }

    /// `POST auth/v4`: signs in with a password proof. Never retried. The
    /// caller must check [`PasswordSession::server_proof`] before it uses the
    /// session. `check` is a human check that the user has passed.
    pub async fn password_sign_in(
        &self,
        username: &str,
        srp_session: &str,
        client_ephemeral: &str,
        client_proof: &str,
        check: Option<&HumanCheck>,
    ) -> Result<PasswordSession, ApiError> {
        let mut body = Body::json(&serde_json::json!({
            "Username": username,
            "ClientEphemeral": client_ephemeral,
            "ClientProof": client_proof,
            "SRPSession": srp_session,
        }))?;
        if let (Body::Json(json), Some(check)) = (&mut body, check) {
            body = Body::Checked(std::mem::take(json), check.clone());
        }
        self.call(Method::POST, "auth/v4", body, Auth::Password)
            .await
    }

    /// `POST auth/v4/2fa`: the second step, with a code from an authenticator
    /// app. Returns whether Proton took it (code 8002 if not). Never retried.
    pub async fn second_step(&self, code: &str) -> Result<bool, ApiError> {
        let body = Body::json(&serde_json::json!({ "TwoFactorCode": code }))?;
        let answer: Result<Empty, _> = self
            .call(Method::POST, "auth/v4/2fa", body, Auth::SecondStep)
            .await;
        match answer {
            Ok(_) => Ok(true),
            Err(error) if error.is_wrong_password() => Ok(false),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_human_check_is_read_and_leads_to_protons_page() {
        // The shape in the tests of Proton's `go-proton-api`.
        let error = ApiError::Api {
            status: 422,
            code: 9001,
            message: String::new(),
            details: Some(serde_json::json!({
                "HumanVerificationMethods": ["captcha", "email"],
                "HumanVerificationToken": "a&b",
            })),
        };
        let check = error.human_check().expect("a check");
        assert_eq!(
            check.url(),
            "https://verify.proton.me/?methods=captcha%2cemail&token=a%26b"
        );
        assert!(!format!("{check:?}").contains("a&b"));
        assert!(ApiError::Http { status: 422 }.human_check().is_none());
    }

    #[test]
    fn a_code_fits_unless_there_is_only_a_security_key() {
        let steps = [0, 1, 2, 3].map(|enabled| SecondStep { enabled });
        assert_eq!(steps.map(SecondStep::is_needed), [false, true, true, true]);
        assert_eq!(
            steps.map(SecondStep::takes_code),
            [false, true, false, true]
        );
    }
}
