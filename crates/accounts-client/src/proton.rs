//! A Proton client that works through Connectivity's service.

use std::pin::Pin;
use std::sync::Arc;

use account_guard::{Answer, CallKind, Gate, Pass, Refusal};
use async_trait::async_trait;
use proton_api::{ApiClient, ApiClientConfig, ApiError, Renewer, Session};
use proton_auth::AccountKeys;

use crate::client::{Line, finish};
use crate::protocol::Tokens;
use crate::{AccountId, Accounts, Failure, Way};

/// The settings of a client that uses a session made in one way.
#[must_use]
pub fn proton_client(way: Way, base_url: &str) -> ApiClientConfig {
    match way {
        // No Proton account has a browser's login.
        Way::ServicePage | Way::Browser => ApiClientConfig::new(base_url),
        Way::Password => ApiClientConfig::for_password(base_url),
    }
}

/// Asks the service before every call.
struct RemoteGate {
    accounts: Accounts,
    account: AccountId,
}

struct RemotePass(Line);

fn refusal(failure: &Failure) -> Refusal {
    match failure {
        Failure::Stopped(refusal) => *refusal,
        Failure::Gone | Failure::NotAllowed => Refusal::NotAllowed,
        _ => Refusal::Unreachable,
    }
}

#[async_trait]
impl Gate for RemoteGate {
    async fn enter(&self, kind: CallKind, call: &str) -> Result<Box<dyn Pass>, Refusal> {
        match self.accounts.enter(&self.account, kind, call).await {
            Ok(line) => Ok(Box::new(RemotePass(line))),
            Err(failure) => {
                tracing::debug!(%failure, "a call was not let through");
                Err(refusal(&failure))
            }
        }
    }
}

#[async_trait]
impl Pass for RemotePass {
    async fn finish(self: Box<Self>, answer: Answer) {
        if let Err(failure) = finish(self.0, &answer).await {
            // The service saw the line close, and counts it as no answer.
            tracing::warn!(%failure, "can't tell the service how a call went");
        }
    }
}

impl Renewer for RemoteGate {
    fn renew<'a>(
        &'a self,
        failed: &'a Session,
    ) -> Pin<Box<dyn Future<Output = Result<Session, ApiError>> + Send + 'a>> {
        Box::pin(async move {
            let failed = Tokens {
                uid: failed.uid.clone(),
                access_token: failed.access_token.clone(),
            };
            match self.accounts.renew(&self.account, failed).await {
                Ok(tokens) => Ok(session(&tokens)),
                Err(failure) => Err(ApiError::Stopped(refusal(&failure))),
            }
        })
    }
}

/// The session as the client wants it. The refresh token is the service's.
fn session(tokens: &Tokens) -> Session {
    Session {
        uid: tokens.uid.clone(),
        access_token: tokens.access_token.clone(),
        refresh_token: String::new(),
    }
}

impl Accounts {
    /// What lets an account's calls through: a client for any service asks it
    /// before every call. Sends nothing itself.
    #[must_use]
    pub fn gate(&self, account: &AccountId) -> Arc<dyn Gate> {
        Arc::new(RemoteGate {
            accounts: self.clone(),
            account: account.clone(),
        })
    }

    /// A client for a Proton account, and the account's unlocked keys. The
    /// client asks the service before every call and gets renewed sessions
    /// from it. The session is of the [kind](crate::Way) that this app needs. Calls: 2 (the keys).
    pub async fn proton(
        &self,
        account: &AccountId,
    ) -> Result<(Arc<ApiClient>, AccountKeys), Failure> {
        let credentials = self.credentials(account).await?;
        let gate = Arc::new(RemoteGate {
            accounts: self.clone(),
            account: account.clone(),
        });
        let api = ApiClient::new(
            proton_client(credentials.way, &credentials.base_url),
            Arc::clone(&gate) as Arc<dyn Gate>,
        )
        .map_err(|error| Failure::Service(error.to_string()))?;
        api.set_session(Some(session(&credentials.session)));
        api.set_renewer(gate);
        let keys = proton_auth::unlock_account(&api, &credentials.key_passphrases)
            .await
            .map_err(|error| match error {
                proton_auth::AuthError::Api(ApiError::Stopped(refusal)) => {
                    Failure::Stopped(refusal)
                }
                proton_auth::AuthError::Api(error) if error.is_offline() => Failure::Service(
                    "Can't reach Proton. Check your internet connection.".to_owned(),
                ),
                other => Failure::Service(other.to_string()),
            })?;
        Ok((Arc::new(api), keys))
    }
}
