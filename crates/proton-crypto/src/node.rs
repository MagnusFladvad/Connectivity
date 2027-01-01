//! Node keys, names and name hashes.
//!
//! Recipes from Proton's Drive SDK: JS `crypto/driveCrypto.ts` (`generateKey`,
//! `decryptKey`, `encryptNodeName`, `generateLookupHash`, `generateHashKey`) and C#
//! `Nodes/NodeOperations.cs` (`GetCommonCreationParameters`).

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use proton_rpgp::{
    AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Decryptor, EncryptedMessage,
    ExternalDetachedSignature, HAZARD_AEAD_PROFILE, LockedPrivateKey, PrivateKey, PublicKey,
    SessionKey,
};
use rand::Rng;
use sha2::Sha256;

use crate::caught::caught;
use crate::clock;
use crate::{CryptoError, Secret, Verification, Verified};

/// The user ID Proton's desktop SDK gives every node key (C# `NodeOperations`).
pub(crate) const KEY_NAME: &str = "Drive key";
pub(crate) const KEY_EMAIL: &str = "no-reply@proton.me";

/// Files get AEAD-capable keys (`PgpProfile.ProtonAead`), folders don't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// A folder.
    Folder,
    /// A file.
    File,
}

/// A decrypted node key, with what's needed to re-encrypt its passphrase when
/// the node moves.
#[derive(Clone, Debug)]
pub struct NodeKeys {
    /// The unlocked node key.
    pub key: PrivateKey,
    /// Its passphrase.
    pub passphrase: Secret,
    /// Session key of the encrypted passphrase (reused on move, as the SDK does).
    pub passphrase_session_key: SessionKey,
}

/// A freshly generated node key, ready to send.
#[derive(Clone, Debug)]
pub struct NewNodeKey {
    /// `NodeKey`: the armored key, locked with the passphrase.
    pub armored_key: String,
    /// `NodePassphrase`: the passphrase encrypted to the parent key.
    pub armored_passphrase: String,
    /// `NodePassphraseSignature`: detached signature over the passphrase.
    pub armored_passphrase_signature: String,
    /// The decrypted key, for encrypting the node's content and children.
    pub keys: NodeKeys,
}

fn armored(message: &EncryptedMessage, what: &'static str) -> Result<String, CryptoError> {
    let bytes = message.armor().map_err(|e| CryptoError::encrypt(what, e))?;
    String::from_utf8(bytes).map_err(|e| CryptoError::encrypt(what, e))
}

pub(crate) fn utf8(bytes: Vec<u8>, what: &'static str) -> Result<String, CryptoError> {
    String::from_utf8(bytes).map_err(|e| CryptoError::invalid(what, e))
}

/// 32 random bytes as base64 (SDK `generatePassphrase`; base64 so every client
/// can handle it).
pub(crate) fn random_passphrase() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    BASE64.encode(bytes)
}

/// Generates a node key for a new file or folder under `parent`, signed by
/// `signer` (the share address key).
pub fn generate_node_key(
    kind: NodeKind,
    parent: &PrivateKey,
    signer: &PrivateKey,
) -> Result<NewNodeKey, CryptoError> {
    let profile = match kind {
        NodeKind::Folder => DEFAULT_PROFILE.clone(),
        NodeKind::File => HAZARD_AEAD_PROFILE.clone(),
    };
    let passphrase = random_passphrase();
    let key = clock::key_generator(profile.clone())
        .with_user_id(KEY_NAME, KEY_EMAIL)
        .generate()
        .map_err(|e| CryptoError::encrypt("generate a node key", e))?;
    let armored_key = key
        .export(&profile, passphrase.as_bytes(), DataEncoding::Armored)
        .map_err(|e| CryptoError::encrypt("lock the node key", e))?;
    let armored_key = utf8(armored_key, "node key")?;
    // The passphrase itself is never AEAD-encrypted (SDK note on AEAD).
    let session_key = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(parent.as_public_key())
        .generate_session_key()
        .map_err(|e| CryptoError::encrypt("make a passphrase session key", e))?;
    let (armored_passphrase, armored_passphrase_signature) =
        encrypt_passphrase(passphrase.as_bytes(), &session_key, parent, signer)?;
    Ok(NewNodeKey {
        armored_key,
        armored_passphrase,
        armored_passphrase_signature,
        keys: NodeKeys {
            key,
            passphrase: Secret::new(passphrase.into_bytes()),
            passphrase_session_key: session_key,
        },
    })
}

/// Encrypts a node passphrase to `parent` with `session_key` and signs it
/// (detached, over the plaintext). Used for new nodes and, with the node's
/// existing session key, when moving it to another folder.
pub fn encrypt_passphrase(
    passphrase: &[u8],
    session_key: &SessionKey,
    parent: &PrivateKey,
    signer: &PrivateKey,
) -> Result<(String, String), CryptoError> {
    encrypt_passphrase_to(passphrase, session_key, &[parent.as_public_key()], signer)
}

/// [`encrypt_passphrase`] for several recipients.
pub(crate) fn encrypt_passphrase_to(
    passphrase: &[u8],
    session_key: &SessionKey,
    recipients: &[&PublicKey],
    signer: &PrivateKey,
) -> Result<(String, String), CryptoError> {
    let message = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_session_key(session_key)
        .with_encryption_keys(recipients.iter().copied())
        .with_signing_key(signer)
        .using_detached_signature(false)
        .encrypt(passphrase)
        .map_err(|e| CryptoError::encrypt("encrypt the node passphrase", e))?;
    let signature = message
        .detached_signature()
        .ok_or_else(|| CryptoError::encrypt("sign the node passphrase", "no signature produced"))?
        .armored()
        .map_err(|e| CryptoError::encrypt("armor the passphrase signature", e))?;
    Ok((
        armored(&message, "armor the node passphrase")?,
        utf8(signature, "signature")?,
    ))
}

/// Decrypts a node (or share) key: the passphrase with the parent's keys, its
/// signature checked against `verification_keys`, then the key itself.
pub fn decrypt_node_key(
    armored_key: &str,
    armored_passphrase: &str,
    armored_passphrase_signature: Option<&str>,
    parent_keys: &[PrivateKey],
    verification_keys: &[PublicKey],
) -> Result<Verified<NodeKeys>, CryptoError> {
    caught("node key", || {
        let message = EncryptedMessage::from_armor(armored_passphrase.as_bytes())
            .map_err(|e| CryptoError::invalid("node passphrase", e))?;
        let key_packets = message
            .as_key_packets()
            .map_err(|e| CryptoError::invalid("node passphrase", e))?;
        let session_key = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(parent_keys)
            .decrypt_session_key(key_packets)
            .map_err(|e| CryptoError::decrypt("node passphrase", e))?;
        let mut decryptor = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_session_key(&session_key)
            .with_verification_keys(verification_keys);
        if let Some(signature) = armored_passphrase_signature {
            decryptor = decryptor.with_external_detached_signature(
                ExternalDetachedSignature::new_unencrypted(
                    signature.as_bytes(),
                    DataEncoding::Armored,
                ),
            );
        }
        let decrypted = decryptor
            .decrypt(armored_passphrase.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt("node passphrase", e))?;
        let verification = if armored_passphrase_signature.is_some() {
            Verification::from_result(&decrypted.verification_result)
        } else {
            Verification::NotSigned
        };
        let passphrase = Secret::new(decrypted.data);
        let key = LockedPrivateKey::import(armored_key.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::invalid("node key", e))?
            .unlock(passphrase.as_bytes(), proton_rpgp::KeyLock::Expected)
            .map_err(|e| CryptoError::decrypt("node key", e))?;
        Ok(Verified {
            value: NodeKeys {
                key,
                passphrase,
                passphrase_session_key: session_key,
            },
            verification,
        })
    })
}

/// Decrypts a name with the parent's key; the embedded signature is checked
/// against the name signer's keys.
pub fn decrypt_name(
    armored_name: &str,
    parent: &PrivateKey,
    verification_keys: &[PublicKey],
) -> Result<Verified<String>, CryptoError> {
    caught("name", || {
        let decrypted = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_key(parent)
            .with_verification_keys(verification_keys)
            .decrypt(armored_name.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt("name", e))?;
        let verification = Verification::from_result(&decrypted.verification_result);
        Ok(Verified {
            value: utf8(decrypted.data, "name")?,
            verification,
        })
    })
}

/// The session key of an encrypted name; renames re-use it (SDK `encryptNewName`).
pub fn name_session_key(
    armored_name: &str,
    parent: &PrivateKey,
) -> Result<SessionKey, CryptoError> {
    caught("name session key", || {
        let message = EncryptedMessage::from_armor(armored_name.as_bytes())
            .map_err(|e| CryptoError::invalid("name", e))?;
        let key_packets = message
            .as_key_packets()
            .map_err(|e| CryptoError::invalid("name", e))?;
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_key(parent)
            .decrypt_session_key(key_packets)
            .map_err(|e| CryptoError::decrypt("name session key", e))
    })
}

/// Encrypts a name to `parent` and signs it (embedded signature). Pass the old
/// name's session key when renaming or moving an existing node.
pub fn encrypt_name(
    name: &str,
    parent: &PrivateKey,
    session_key: Option<&SessionKey>,
    signer: &PrivateKey,
) -> Result<String, CryptoError> {
    let mut encryptor = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(parent.as_public_key())
        .with_signing_key(signer);
    if let Some(session_key) = session_key {
        encryptor = encryptor.with_session_key(session_key);
    }
    let message = encryptor
        .encrypt(name.as_bytes())
        .map_err(|e| CryptoError::encrypt("encrypt a name", e))?;
    armored(&message, "armor a name")
}

/// The name's lookup hash: HMAC-SHA256 with the parent's hash key, lowercase hex
/// (SDK `generateLookupHash`).
///
/// # Panics
///
/// Never: HMAC accepts keys of any length.
#[must_use]
pub fn lookup_hash(name: &str, parent_hash_key: &[u8]) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(parent_hash_key).expect("HMAC takes keys of any length");
    mac.update(name.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            use std::fmt::Write;
            write!(out, "{byte:02x}").expect("writing to a String can't fail");
            out
        })
}

/// Generates a folder's hash key: 32 random bytes as base64, encrypted to and
/// signed by the folder's own key (SDK `generateHashKey`).
pub fn generate_hash_key(node_key: &PrivateKey) -> Result<(String, Secret), CryptoError> {
    let hash_key = random_passphrase().into_bytes();
    let message = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(node_key.as_public_key())
        .with_signing_key(node_key)
        .encrypt(&hash_key)
        .map_err(|e| CryptoError::encrypt("encrypt a hash key", e))?;
    Ok((
        armored(&message, "armor a hash key")?,
        Secret::new(hash_key),
    ))
}

/// Decrypts a folder's hash key. It's signed by the folder key; some older
/// clients signed with the address key, so those may be passed too.
pub fn decrypt_hash_key(
    armored_hash_key: &str,
    node_key: &PrivateKey,
    other_signers: &[PublicKey],
) -> Result<Verified<Secret>, CryptoError> {
    caught("hash key", || {
        let mut verification_keys = vec![node_key.as_public_key()];
        verification_keys.extend(other_signers);
        let decrypted = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_key(node_key)
            .with_verification_keys(verification_keys)
            .decrypt(armored_hash_key.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt("hash key", e))?;
        let verification = Verification::from_result(&decrypted.verification_result);
        Ok(Verified {
            value: Secret::new(decrypted.data),
            verification,
        })
    })
}
