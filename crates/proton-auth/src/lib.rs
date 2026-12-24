//! Signing in to Proton and unlocking the account's keys.
//!
//! The user signs in on Proton's own page in the browser, which gives us a
//! session of our own and the password that locks the keys. We never see the
//! account's password (docs/apis/proton.md).

mod browser;
mod error;
mod keys;

pub use browser::{BrowserLogin, POLL_INTERVAL, SIGN_IN_TIMEOUT, WEB_CLIENT_ID};
pub use error::AuthError;
pub use keys::{AccountKeys, AddressKeys, KeyPassphrases, unlock, unlock_account};
