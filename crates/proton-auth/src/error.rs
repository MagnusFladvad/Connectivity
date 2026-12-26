//! Sign-in and unlocking errors, in terms the user can act on.

use proton_api::ApiError;
use proton_crypto::CryptoError;

/// Why signing in or unlocking failed.
#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum AuthError {
    /// The sign-in wasn't approved in time.
    #[error("the sign-in link expired")]
    SignInExpired,
    /// Proton gave a session, but its key password opens none of the keys.
    #[error("Proton gave a session, but no key for the encrypted data")]
    KeysLocked,
    /// The password was accepted by something that isn't Proton.
    #[error("the server could not prove that it is Proton")]
    NotProton,
    /// An API failure (offline, refused, …).
    #[error(transparent)]
    Api(#[from] ApiError),
    /// A crypto failure.
    #[error(transparent)]
    Crypto(#[from] CryptoError),
}
