//! Signing in with the password, as Proton Mail Bridge does (`go-proton-api`,
//! `NewClientWithLoginWithHVToken`). The password never leaves this program:
//! Proton gets a proof of it (SRP).

use proton_api::{ApiClient, HumanCheck, KeySalt, SecondStep, Session};
use proton_crypto::{PasswordProof, PasswordQuestion, key_passphrase};

use crate::{AuthError, KeyPassphrases};

/// What a sign-in with the password gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedIn {
    /// What the session may do.
    pub scopes: Vec<String>,
    /// The second step that is still needed before it may do the rest.
    pub second_step: SecondStep,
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
    let (srp_session, proof) = prove(api, username, password).await?;
    let session = api
        .password_sign_in(
            username,
            &srp_session,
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
        second_step: session.second_step,
        has_second_password: session.password_mode == 2,
    };
    api.set_session(Some(Session {
        uid: session.uid,
        access_token: session.access_token,
        refresh_token: session.refresh_token,
    }));
    Ok(signed_in)
}

/// Proves the password again on a session that has it, which gives the session
/// the scope `locked` for a short time. Nothing is tried again.
pub async fn confirm_password(
    api: &ApiClient,
    username: &str,
    password: &str,
) -> Result<(), AuthError> {
    let (srp_session, proof) = prove(api, username, password).await?;
    let server_proof = api
        .password_again(&srp_session, proof.client_ephemeral(), proof.client_proof())
        .await?;
    if proof.proves_server(&server_proof) {
        Ok(())
    } else {
        Err(AuthError::NotProton)
    }
}

/// Asks Proton's question, and works out the proof for it. Returns also which
/// exchange it belongs to.
async fn prove(
    api: &ApiClient,
    username: &str,
    password: &str,
) -> Result<(String, PasswordProof), AuthError> {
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
    Ok((question.srp_session, proof))
}

impl KeyPassphrases {
    /// Works out what opens the user's keys. `password` is the second one if
    /// the account has two.
    pub fn from_password(salts: &[KeySalt], password: &str) -> Result<Self, AuthError> {
        let mut passphrases = Vec::new();
        for key in salts {
            if let Some(salt) = key.salt.as_ref().filter(|salt| !salt.is_empty()) {
                passphrases.push((key.id.clone(), key_passphrase(password, salt)?));
            }
        }
        Ok(Self::of(passphrases))
    }
}
