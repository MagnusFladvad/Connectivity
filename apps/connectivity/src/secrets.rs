//! Where the sign-ins are kept: in the desktop's keyring (`KWallet`, GNOME
//! Keyring), or in files only the user can read, for a computer without one.

use std::path::PathBuf;

use accounts_client::{AccountId, Way};
use browser_login::Cookie;
use proton_api::Session;
use proton_auth::KeyPassphrases;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::files;

/// What an account needs between runs. Never a password.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Secret {
    /// The session from its page, with its refresh token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<Session>,
    /// The session made with the password, with its refresh token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password_session: Option<Session>,
    /// What opens the account's keys.
    pub key_passphrases: KeyPassphrases,
    /// The cookies of a login that was imported from a browser.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    login: Vec<Kept>,
}

/// One cookie, as stored.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    name: String,
    value: Zeroizing<String>,
    domain: String,
    path: String,
    secure: bool,
    http_only: bool,
    expires: Option<u64>,
}

impl Secret {
    /// What a first sign-in gives.
    pub fn new(way: Way, session: Session, key_passphrases: KeyPassphrases) -> Self {
        let mut secret = Self {
            key_passphrases,
            ..Self::default()
        };
        secret.set_session(way, Some(session));
        secret
    }

    /// What an imported login gives.
    pub fn of_login(cookies: &[Cookie]) -> Self {
        let login = cookies
            .iter()
            .map(|cookie| Kept {
                name: cookie.name.clone(),
                value: Zeroizing::new(cookie.value().to_owned()),
                domain: cookie.domain.clone(),
                path: cookie.path.clone(),
                secure: cookie.secure,
                http_only: cookie.http_only,
                expires: cookie.expires,
            })
            .collect();
        Self {
            login,
            ..Self::default()
        }
    }

    /// The imported login's cookies.
    pub fn login(&self) -> Vec<Cookie> {
        self.login
            .iter()
            .map(|kept| {
                let value = kept.value.to_string();
                let mut cookie = Cookie::new(kept.name.clone(), value, kept.domain.clone());
                cookie.path.clone_from(&kept.path);
                cookie.secure = kept.secure;
                cookie.http_only = kept.http_only;
                cookie.expires = kept.expires;
                cookie
            })
            .collect()
    }

    /// The session made in one way.
    pub fn session(&self, way: Way) -> Option<&Session> {
        match way {
            Way::ServicePage => self.session.as_ref(),
            Way::Password => self.password_session.as_ref(),
            // A browser's login is no Proton session: see `login`.
            Way::Browser => None,
        }
    }

    /// Replaces or forgets the session made in one way.
    pub fn set_session(&mut self, way: Way, session: Option<Session>) {
        match way {
            Way::ServicePage => self.session = session,
            Way::Password => self.password_session = session,
            Way::Browser => {}
        }
    }
}

/// Why a sign-in could not be stored or read.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SecretError(String);

fn failed(error: impl std::fmt::Display) -> SecretError {
    SecretError(error.to_string())
}

/// A place for secrets, one item per account.
#[derive(Clone, Debug)]
pub enum Secrets {
    /// The desktop's keyring.
    Keyring,
    /// A folder of files with mode 0600. Not encrypted: only for a server or
    /// a desktop without a keyring, and only when the user chose it.
    Files(PathBuf),
}

/// What marks our items in the keyring. `connectivity-accounts` is the app's
/// name from before it could open the other apps; it stays, so that an update
/// finds the sign-ins that are there.
fn attributes(account: &AccountId) -> [(&'static str, &str); 2] {
    [
        ("application", "connectivity-accounts"),
        ("account", &account.0),
    ]
}

async fn keyring() -> Result<oo7::Keyring, SecretError> {
    let keyring = oo7::Keyring::new().await.map_err(failed)?;
    keyring.unlock().await.map_err(failed)?;
    Ok(keyring)
}

impl Secrets {
    /// Reads an account's secret, if there is one.
    pub async fn load(&self, account: &AccountId) -> Result<Option<Secret>, SecretError> {
        let bytes = match self {
            Self::Keyring => {
                let items = keyring()
                    .await?
                    .search_items(&attributes(account))
                    .await
                    .map_err(failed)?;
                match items.first() {
                    Some(item) => Some(item.secret().await.map_err(failed)?.as_bytes().to_vec()),
                    None => None,
                }
            }
            Self::Files(folder) => files::read(&file(folder, account)).map_err(failed)?,
        };
        let Some(bytes) = bytes.map(Zeroizing::new) else {
            return Ok(None);
        };
        // The error could quote the secret, so it isn't passed on.
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| failed("the stored sign-in is damaged"))
    }

    /// Stores an account's secret in place of the one there was.
    pub async fn save(&self, account: &AccountId, secret: &Secret) -> Result<(), SecretError> {
        let bytes = Zeroizing::new(serde_json::to_vec(secret).map_err(failed)?);
        match self {
            Self::Keyring => keyring()
                .await?
                .create_item(
                    "Connectivity account",
                    &attributes(account),
                    bytes.as_slice(),
                    true,
                )
                .await
                .map_err(failed),
            Self::Files(folder) => {
                app_core::files::write_private(&file(folder, account), &bytes).map_err(failed)
            }
        }
    }

    /// Forgets an account's secret.
    pub async fn remove(&self, account: &AccountId) -> Result<(), SecretError> {
        match self {
            Self::Keyring => keyring()
                .await?
                .delete(&attributes(account))
                .await
                .map_err(failed),
            Self::Files(folder) => files::remove(&file(folder, account)).map_err(failed),
        }
    }
}

fn file(folder: &std::path::Path, account: &AccountId) -> PathBuf {
    folder.join(format!("{account}.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(uid: &str) -> Session {
        Session {
            uid: uid.to_owned(),
            access_token: "access".to_owned(),
            refresh_token: "refresh".to_owned(),
        }
    }

    #[test]
    fn a_secret_from_an_earlier_version_is_read() {
        let stored = r#"{"session":{"uid":"one","access_token":"a","refresh_token":"r"},
            "key_passphrases":{}}"#;
        let mut secret: Secret = serde_json::from_str(stored).expect("is read");
        let uid = |secret: &Secret, way| secret.session(way).map(|s| s.uid.clone());
        assert_eq!(uid(&secret, Way::ServicePage).as_deref(), Some("one"));
        assert_eq!(uid(&secret, Way::Password), None);

        secret.set_session(Way::Password, Some(session("two")));
        let stored = serde_json::to_vec(&secret).expect("is written");
        let secret: Secret = serde_json::from_slice(&stored).expect("is read");
        assert_eq!(uid(&secret, Way::ServicePage).as_deref(), Some("one"));
        assert_eq!(uid(&secret, Way::Password).as_deref(), Some("two"));
    }
}
