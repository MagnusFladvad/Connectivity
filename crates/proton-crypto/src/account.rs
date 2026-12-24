//! Unlocking the account's keys, as Proton's desktop account
//! SDK (`ProtonApiSession.ApplyDataPasswordAsync`) and `proton-crypto-account`
//! (`import_key_with_token`) do it.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_rpgp::{
    AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Decryptor, ExternalDetachedSignature,
    LockedPrivateKey, PrivateKey, PublicKey,
};

use crate::caught::caught;
use crate::{CryptoError, Secret};

/// Derives a key's passphrase from the password and that key's salt (base64):
/// bcrypt via `proton-srp`, without the 29-character bcrypt prefix.
pub fn key_passphrase(password: &str, key_salt: &str) -> Result<Secret, CryptoError> {
    let salt = BASE64
        .decode(key_salt)
        .map_err(|e| CryptoError::invalid("key salt", e))?;
    let hash = proton_srp::mailbox_password_hash(password, &salt)
        .map_err(|e| CryptoError::encrypt("derive the key passphrase", e))?;
    Ok(Secret::new(hash.hashed_password().to_vec()))
}

/// Unlocks an armored user key with its passphrase.
pub fn unlock_user_key(armored: &str, passphrase: &Secret) -> Result<PrivateKey, CryptoError> {
    caught("private key", || unlock(armored, passphrase.as_bytes()))
}

/// Unlocks an address key. Modern keys carry a `token` (the key's passphrase,
/// encrypted to the user key) and a `signature` over it by the user key; legacy
/// keys are locked with the user key passphrase instead.
pub fn unlock_address_key(
    armored: &str,
    token: Option<&str>,
    signature: Option<&str>,
    user_keys: &[PrivateKey],
    legacy_passphrase: Option<&Secret>,
) -> Result<PrivateKey, CryptoError> {
    caught("address key", || {
        let (Some(token), Some(signature)) = (token, signature) else {
            let passphrase = legacy_passphrase.ok_or(CryptoError::WrongPassphrase)?;
            return unlock(armored, passphrase.as_bytes());
        };
        let decrypted = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(user_keys)
            .with_verification_keys(user_keys.iter().map(AsPublicKeyRef::as_public_key))
            .with_external_detached_signature(ExternalDetachedSignature::new_unencrypted(
                signature.as_bytes(),
                DataEncoding::Armored,
            ))
            .decrypt(token.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt("address key token", e))?;
        if let Err(error) = &decrypted.verification_result {
            return Err(CryptoError::decrypt(
                "address key token",
                format!("bad signature: {error}"),
            ));
        }
        let token = Secret::new(decrypted.data);
        unlock(armored, token.as_bytes())
    })
}

/// Reads an armored public key (another address's, from `core/v4/keys/all`), to
/// check its signatures.
pub fn import_public_key(armored: &str) -> Result<PublicKey, CryptoError> {
    caught("public key", || {
        PublicKey::import(armored.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::invalid("public key", e))
    })
}

fn unlock(armored: &str, passphrase: &[u8]) -> Result<PrivateKey, CryptoError> {
    let locked = LockedPrivateKey::import(armored.as_bytes(), DataEncoding::Armored)
        .map_err(|e| CryptoError::invalid("private key", e))?;
    locked
        .unlock(passphrase, proton_rpgp::KeyLock::Expected)
        .map_err(|_| CryptoError::WrongPassphrase)
}
