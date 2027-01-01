//! Signing in through the browser: the sign-in page sends
//! the key password back encrypted to a key only this client has, which went
//! to the page in the sign-in link's fragment. Proton's account SDK,
//! `incubating/account/js/src/authWeb.ts`.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rand::Rng;
use serde::Deserialize;
use zeroize::Zeroizing;

use crate::{CryptoError, Secret};

/// The additional data the payload is sealed with.
const FORK_AAD: &[u8] = b"fork";
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

/// A new random key for one browser sign-in.
#[must_use]
pub fn new_fork_key() -> Secret {
    let mut key = vec![0u8; 32];
    rand::rng().fill_bytes(&mut key);
    Secret::new(key)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ForkPayload {
    key_password: String,
}

/// The key password in a forked session's `Payload`: base64 of nonce (12) ‖
/// ciphertext ‖ tag (16), AES-256-GCM with additional data `fork`, holding
/// JSON `{"keyPassword": …}`.
///
/// # Errors
///
/// When the payload doesn't decrypt with `key` or isn't that JSON.
pub fn decrypt_fork_payload(key: &Secret, payload: &str) -> Result<Secret, CryptoError> {
    let invalid = |reason: String| CryptoError::Invalid {
        what: "sign-in payload",
        reason,
    };
    let blob = BASE64
        .decode(payload.trim())
        .map_err(|e| invalid(e.to_string()))?;
    if blob.len() < NONCE_LEN + TAG_LEN || key.as_bytes().len() != 32 {
        return Err(invalid("too short".to_owned()));
    }
    let cipher = Aes256Gcm::new_from_slice(key.as_bytes()).map_err(|e| invalid(e.to_string()))?;
    let (nonce, sealed) = blob.split_at(NONCE_LEN);
    let plain = cipher
        .decrypt(
            &Nonce::try_from(nonce).map_err(|e| invalid(e.to_string()))?,
            Payload {
                msg: sealed,
                aad: FORK_AAD,
            },
        )
        .map_err(|_| CryptoError::Decrypt {
            what: "sign-in payload",
            reason: "it wasn't sealed with this sign-in's key".to_owned(),
        })?;
    let plain = Zeroizing::new(plain);
    let parsed: ForkPayload = serde_json::from_slice(&plain).map_err(|e| invalid(e.to_string()))?;
    let password = Zeroizing::new(parsed.key_password);
    Ok(Secret::new(password.as_bytes().to_vec()))
}

#[cfg(test)]
mod tests {
    use aes_gcm::aead::{Aead, Payload};
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64;

    use super::{decrypt_fork_payload, new_fork_key};

    /// What the sign-in page does.
    fn seal(key: &[u8], json: &str) -> String {
        let cipher = Aes256Gcm::new_from_slice(key).expect("key");
        let nonce = [7u8; 12];
        let sealed = cipher
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: json.as_bytes(),
                    aad: b"fork",
                },
            )
            .expect("seals");
        BASE64.encode([nonce.as_slice(), &sealed].concat())
    }

    #[test]
    fn the_key_password_comes_out_and_other_keys_fail() {
        let key = new_fork_key();
        let payload = seal(
            key.as_bytes(),
            r#"{"type":"default","keyPassword":"abc$2y$10$xyz"}"#,
        );
        let password = decrypt_fork_payload(&key, &payload).expect("decrypts");
        assert_eq!(password.as_bytes(), b"abc$2y$10$xyz");
        assert!(decrypt_fork_payload(&new_fork_key(), &payload).is_err());
        assert!(decrypt_fork_payload(&key, "AAAA").is_err());
    }
}
