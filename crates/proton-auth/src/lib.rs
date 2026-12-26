//! Signing in to Proton and unlocking the account's keys.
//!
//! The user signs in on Proton's own page in the browser, which gives us a
//! session of our own and the password that locks the keys. We never see the
//! account's password (docs/apis/proton.md). [`sign_in_with_password`] is the
//! other way, for what the first session may not do. There the password is
//! typed in the app, and Proton gets a proof of it.

mod browser;
mod error;
mod keys;
mod password;

pub use browser::{BrowserLogin, POLL_INTERVAL, SIGN_IN_TIMEOUT, WEB_CLIENT_ID, session_for_drive};
pub use error::AuthError;
pub use keys::{AccountKeys, AddressKeys, KeyPassphrases, unlock, unlock_account};
pub use password::{SignedIn, confirm_password, sign_in_with_password};
