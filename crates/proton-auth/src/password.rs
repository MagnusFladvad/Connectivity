//! Signing in with the password, as Proton Mail Bridge does (`go-proton-api`,
//! `NewClientWithLoginWithHVToken`). The password never leaves this program:
//! Proton gets a proof of it (SRP).

use proton_api::{ApiClient, HumanCheck, Session};
use proton_crypto::{PasswordProof, PasswordQuestion, key_passphrase};

use crate::{AuthError, KeyPassphrases};

/// What a sign-in with the password gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedIn {
    /// What the session may do.
    pub scopes: Vec<String>,
    /// Whether a second step is still needed before it may do the rest.
    pub needs_second_step: bool,
    /// Whether the keys have a password of their own.
    pub has_second_password: bool,
}

/// Signs in once, and sets the session on `api`. Nothing is tried again.
///
/// If Proton asks whether a person is there, the error holds the
/// [question](proton_api::ApiError::human_check). Once the user has answered it
/// on Proton's page, call this again with it as `check`.
pub async fn sign_in_with_password(
    api: &ApiClient,
    username: &str,
    password: &str,
    check: Option<&HumanCheck>,
) -> Result<SignedIn, AuthError> {
    let question = api.password_question(username).await?;
    let proof = PasswordProof::new(
        username,
        password,
        PasswordQuestion {
            version: question.version,
            salt: &question.salt,
            modulus: &question.modulus,
            server_ephemeral: &question.server_ephemeral,
        },
    )?;
    let session = api
        .password_sign_in(
            username,
            &question.srp_session,
            proof.client_ephemeral(),
            proof.client_proof(),
            check,
        )
        .await?;
    if !proof.proves_server(&session.server_proof) {
        return Err(AuthError::NotProton);
    }
    let signed_in = SignedIn {
        scopes: session
            .scope
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        needs_second_step: session.second_step.enabled != 0,
        has_second_password: session.password_mode == 2,
    };
    api.set_session(Some(Session {
        uid: session.uid,
        access_token: session.access_token,
        refresh_token: session.refresh_token,
    }));
    Ok(signed_in)
}

/// Works out what opens the user's keys, for [`crate::unlock_account`].
/// `password` is the second one if the account has two.
pub async fn passphrases_from_password(
    api: &ApiClient,
    password: &str,
) -> Result<KeyPassphrases, AuthError> {
    let mut passphrases = Vec::new();
    for key in api.key_salts().await? {
        if let Some(salt) = key.salt.filter(|salt| !salt.is_empty()) {
            passphrases.push((key.id, key_passphrase(password, &salt)?));
        }
    }
    Ok(KeyPassphrases::of(passphrases))
}
