//! Logging in through Proton's sign-in page in the browser,
//! as Proton's Drive SDK does for third-party apps (`authWeb.ts`): Proton forks
//! a session to Connectivity once the user has signed in and approved it, so Proton's
//! own page handles the password, 2FA, security keys and any CAPTCHA.

use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_api::{ApiClient, ForkedSession, Session};
use proton_crypto::Secret;

use crate::{AuthError, KeyPassphrases};

/// The client ID Proton gives third-party Drive apps for browser sign-in.
pub const WEB_CLIENT_ID: &str = "external-drive";

/// How often to ask whether the user approved the sign-in (the SDK's interval).
pub const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// How long a sign-in link stays good (the SDK's limit).
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_mins(10);

/// A sign-in waiting for the user in the browser.
pub struct BrowserLogin {
    selector: String,
    user_code: String,
    key: Secret,
    url: String,
    started: Instant,
}

impl std::fmt::Debug for BrowserLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The URL carries the key; keep it out of logs.
        f.debug_struct("BrowserLogin")
            .field("user_code", &self.user_code)
            .finish_non_exhaustive()
    }
}

/// Proton's account site for an API base URL: `drive-api.` becomes `account.`.
fn account_host(base_url: &str) -> String {
    host(base_url)
        .filter(|host| host.starts_with("drive-api."))
        .map_or_else(
            || "https://account.proton.me".to_owned(),
            |host| format!("https://account.{}", &host["drive-api.".len()..]),
        )
}

/// The host of an `https://host/…` URL.
fn host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    Some(rest.split('/').next().unwrap_or(rest))
}

impl BrowserLogin {
    /// Asks Proton for a sign-in and makes the link to open in the browser.
    pub async fn start(api: &ApiClient) -> Result<Self, AuthError> {
        let fork = api.session_fork_init().await?;
        let key = proton_crypto::new_fork_key();
        let payload = format!(
            "0:{}:{}:{WEB_CLIENT_ID}",
            fork.user_code,
            BASE64.encode(key.as_bytes())
        );
        let url = format!(
            "{}/desktop/login?app=drive&pv=3#payload={}",
            account_host(api.base_url()),
            proton_api::encode_uri_component(&payload)
        );
        Ok(Self {
            selector: fork.selector,
            user_code: fork.user_code,
            key,
            url,
            started: Instant::now(),
        })
    }

    /// The link to open. It carries the key Proton seals the account's key
    /// password to, so show it only to the user.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The code Proton's page shows, so the user can tell it's this sign-in.
    #[must_use]
    pub fn user_code(&self) -> &str {
        &self.user_code
    }

    /// Asks once whether the user approved. On approval the session is set on
    /// `api` and the key passphrases are returned, for [`crate::unlock_account`].
    pub async fn poll(&self, api: &ApiClient) -> Result<Option<KeyPassphrases>, AuthError> {
        if self.started.elapsed() > SIGN_IN_TIMEOUT {
            return Err(AuthError::SignInExpired);
        }
        let Some(forked) = api.session_fork_status(&self.selector).await? else {
            return Ok(None);
        };
        let payload = forked.payload.as_deref().ok_or_else(|| lacks("key"))?;
        let key_password = proton_crypto::decrypt_fork_payload(&self.key, payload)?;
        api.set_session(Some(session_of(forked)?));
        // The key password unlocks every user key (it's what the password
        // flow derives with the primary key's salt).
        let user = api.user().await?;
        let ids = user.keys.iter().map(|key| key.id.clone());
        Ok(Some(KeyPassphrases::same_for(ids, &key_password)))
    }

    /// Polls every `interval` until the user approves or the link expires.
    pub async fn wait(
        &self,
        api: &ApiClient,
        interval: Duration,
    ) -> Result<KeyPassphrases, AuthError> {
        loop {
            if let Some(passphrases) = self.poll(api).await? {
                return Ok(passphrases);
            }
            tokio::time::sleep(interval).await;
        }
    }
}

/// Gets a session for Drive from one that was made with the password, so that
/// the user signs in once. Drive's may do less, and each goes on without the
/// other. It is set on `drive`, a client without a session.
pub async fn session_for_drive(
    with_password: &ApiClient,
    drive: &ApiClient,
) -> Result<(), AuthError> {
    let fork = drive.session_fork_init().await?;
    with_password
        .session_fork_approve(&fork.user_code, WEB_CLIENT_ID)
        .await?;
    let forked = drive.session_fork_status(&fork.selector).await?;
    let forked = forked.ok_or_else(|| lacks("approval"))?;
    drive.set_session(Some(session_of(forked)?));
    Ok(())
}

fn session_of(forked: ForkedSession) -> Result<Session, AuthError> {
    Ok(Session {
        uid: forked.uid,
        access_token: forked.access_token,
        refresh_token: forked.refresh_token.ok_or_else(|| lacks("refresh token"))?,
    })
}

fn lacks(what: &str) -> AuthError {
    let text = format!("the new session came without its {what}");
    AuthError::Api(proton_api::ApiError::Decode(text))
}

#[cfg(test)]
mod tests {
    use super::account_host;

    #[test]
    fn the_sign_in_page_is_on_protons_account_site() {
        assert_eq!(
            account_host("https://drive-api.proton.me/"),
            "https://account.proton.me"
        );
        assert_eq!(
            account_host("https://drive-api.proton.black/"),
            "https://account.proton.black"
        );
        assert_eq!(
            account_host("http://127.0.0.1:4000/"),
            "https://account.proton.me"
        );
    }
}
