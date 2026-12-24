//! Crypto errors.

/// Why a crypto operation failed.
#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum CryptoError {
    /// The password didn't unlock the key.
    #[error("wrong password or passphrase")]
    WrongPassphrase,
    /// Something couldn't be decrypted with the keys at hand.
    #[error("can't decrypt {what}: {reason}")]
    Decrypt {
        /// What was being decrypted.
        what: &'static str,
        /// The underlying error.
        reason: String,
    },
    /// Encrypting, signing or generating failed.
    #[error("can't {what}: {reason}")]
    Encrypt {
        /// What was being done.
        what: &'static str,
        /// The underlying error.
        reason: String,
    },
    /// Input that isn't what Proton sends (bad base64, JSON, armor, …).
    #[error("invalid {what}: {reason}")]
    Invalid {
        /// What was being read.
        what: &'static str,
        /// What was wrong.
        reason: String,
    },
}

// The helpers take the reason by value so callers can write `map_err(|e| ...)`.
#[allow(clippy::needless_pass_by_value)]
impl CryptoError {
    pub(crate) fn decrypt(what: &'static str, reason: impl ToString) -> Self {
        Self::Decrypt {
            what,
            reason: reason.to_string(),
        }
    }

    pub(crate) fn encrypt(what: &'static str, reason: impl ToString) -> Self {
        Self::Encrypt {
            what,
            reason: reason.to_string(),
        }
    }

    pub(crate) fn invalid(what: &'static str, reason: impl ToString) -> Self {
        Self::Invalid {
            what,
            reason: reason.to_string(),
        }
    }
}
