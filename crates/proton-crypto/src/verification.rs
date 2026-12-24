//! Signature check outcomes. A failed check never blocks reading: the
//! caller gets the data and decides what to flag.

use proton_rpgp::{VerificationError, VerificationResult};

/// How a signature check went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verification {
    /// Signed by one of the expected keys.
    Valid,
    /// Not signed at all.
    NotSigned,
    /// Signed, but the check failed (wrong key, altered data, unknown signer).
    Invalid(String),
}

impl Verification {
    /// Whether the signature checked out.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        matches!(self, Self::Valid)
    }

    pub(crate) fn from_result(result: &VerificationResult) -> Self {
        match result {
            Ok(_) => Self::Valid,
            Err(VerificationError::NotSigned) => Self::NotSigned,
            Err(error) => Self::Invalid(error.to_string()),
        }
    }
}

/// A value together with how its signature check went.
#[derive(Clone, Debug)]
pub struct Verified<T> {
    /// The decrypted value.
    pub value: T,
    /// The signature check.
    pub verification: Verification,
}
