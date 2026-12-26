//! Proving that we know the account's password without sending it (SRP).
//!
//! The recipe is `NewClientWithLogin` in Proton's `go-proton-api`, which Proton
//! Mail Bridge signs in with. The mathematics is `proton-srp`'s.

use proton_srp::{SRPAuth, SRPProofB64, SrpHashVersion};

use crate::CryptoError;

/// What Proton asks before a sign-in with the password.
#[derive(Clone, Copy, Debug)]
pub struct PasswordQuestion<'a> {
    /// `Version`: how the password is hashed.
    pub version: u8,
    /// `Salt`, in base64.
    pub salt: &'a str,
    /// `Modulus`, signed by Proton.
    pub modulus: &'a str,
    /// `ServerEphemeral`, in base64.
    pub server_ephemeral: &'a str,
}

/// The answer to a [`PasswordQuestion`], and what Proton must answer to that.
pub struct PasswordProof(SRPProofB64);

impl std::fmt::Debug for PasswordProof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PasswordProof(…)")
    }
}

impl PasswordProof {
    /// Works out the proof. Proton's signature on the modulus is checked first.
    pub fn new(
        username: &str,
        password: &str,
        question: PasswordQuestion<'_>,
    ) -> Result<Self, CryptoError> {
        let version = SrpHashVersion::try_from(question.version)
            .map_err(|e| CryptoError::invalid("password version", e))?;
        let proof = SRPAuth::with_pgp(
            Some(username),
            password,
            version,
            question.salt,
            question.modulus,
            question.server_ephemeral,
        )
        .and_then(|auth| auth.generate_proofs())
        .map_err(|e| CryptoError::invalid("sign-in question", e))?;
        Ok(Self(proof.into()))
    }

    /// `ClientEphemeral`, in base64.
    #[must_use]
    pub fn client_ephemeral(&self) -> &str {
        &self.0.client_ephemeral
    }

    /// `ClientProof`, in base64.
    #[must_use]
    pub fn client_proof(&self) -> &str {
        &self.0.client_proof
    }

    /// Whether `ServerProof` shows that the other side is really Proton: only
    /// it holds what the password is checked against.
    #[must_use]
    pub fn proves_server(&self, server_proof: &str) -> bool {
        self.0.compare_server_proof(server_proof)
    }
}
