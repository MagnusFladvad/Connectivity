//! Why a mail operation failed.

use proton_api::ApiError;
use proton_crypto::CryptoError;

/// Why a mail operation failed.
#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum MailError {
    /// The API call failed.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// Decryption or encryption failed.
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// The account has no such address, or its keys are locked.
    #[error("the account can't use this address")]
    NoAddress,
    /// There is nobody to send it to.
    #[error("the mail has no recipient")]
    NoRecipient,
    /// Proton doesn't take that many.
    #[error("a mail can have at most {0} recipients")]
    TooManyRecipients(usize),
    /// An address that isn't one.
    #[error("\"{0}\" is not an email address")]
    BadAddress(String),
    /// The files are too large for one mail.
    #[error("the files of a mail can be at most 25 MB together")]
    TooLarge,
    /// The user trusts a key of this person, and it can't be used. Sending with
    /// another one would undo what the user decided.
    #[error("the key you trust for {0} can't be used: {1}")]
    TrustedKey(String, String),
    /// The file isn't in the mail.
    #[error("the mail has no such file")]
    NoFile,
    /// A contact that can't be changed safely.
    #[error("the contact can't be changed here: {0}")]
    Contact(String),
    /// The mail can't be decrypted, and why.
    #[error("the mail can't be opened: {0}")]
    Locked(String),
}
