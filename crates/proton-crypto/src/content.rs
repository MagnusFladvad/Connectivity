//! File content: the content key, blocks, the manifest and block verification
//!. Recipes from Proton's Drive SDK: JS `driveCrypto.ts`
//! (`generateContentKey`, `encryptBlock`, `decryptBlock`, `signManifest`), JS
//! `upload/cryptoService.ts` (`verifyBlock`) and C# `RevisionWriter` (4 MiB blocks,
//! 128 KiB AEAD chunks).

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_rpgp::pgp::crypto::aead::ChunkSize;
use proton_rpgp::{
    AeadCiphersuite, AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Decryptor, HAZARD_AEAD_PROFILE,
    PrivateKey, PublicKey, SessionKey, Verifier,
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::caught::{caught, caught_or, panicked};
use crate::clock;
use crate::{CryptoError, Verification, Verified};

/// The session key that encrypts a file's blocks.
#[derive(Clone, Debug)]
pub struct ContentKey(SessionKey);

impl ContentKey {
    /// The underlying session key.
    #[must_use]
    pub fn session_key(&self) -> &SessionKey {
        &self.0
    }
}

/// A new file's content key, ready to send.
#[derive(Clone, Debug)]
pub struct NewContentKey {
    /// `ContentKeyPacket`: the session key encrypted to the node key, base64.
    pub key_packet: String,
    /// `ContentKeyPacketSignature`: armored signature over the session key by the
    /// node key.
    pub armored_signature: String,
    /// The content key itself.
    pub key: ContentKey,
}

/// An encrypted block, ready to upload.
#[derive(Clone, Debug)]
pub struct EncryptedBlock {
    /// The encrypted block.
    pub data: Vec<u8>,
    /// `EncSignature`: the block's signature, encrypted (armored).
    pub enc_signature: String,
    /// SHA-256 of the encrypted block (goes into the manifest).
    pub hash: [u8; 32],
}

/// AEAD chunk size for file content: 128 KiB, as Proton's C# SDK
/// (`PgpDefaults.AeadStreamingChunkLength`). The octet encodes 2^(c+6).
fn content_chunk_size() -> ChunkSize {
    ChunkSize::try_from(11u8).expect("11 is a valid chunk size octet (128 KiB)")
}

/// Generates a file's content key for its (AEAD) node key.
pub fn generate_content_key(node_key: &PrivateKey) -> Result<NewContentKey, CryptoError> {
    let session_key = clock::encryptor(HAZARD_AEAD_PROFILE.clone())
        .with_encryption_key(node_key.as_public_key())
        .with_aead_allowed(Some(AeadCiphersuite::default()))
        .generate_session_key()
        .map_err(|e| CryptoError::encrypt("make a content key", e))?;
    let key_packet = clock::encryptor(HAZARD_AEAD_PROFILE.clone())
        .with_encryption_key(node_key.as_public_key())
        .with_aead_allowed(Some(AeadCiphersuite::default()))
        .encrypt_session_key(&session_key)
        .map_err(|e| CryptoError::encrypt("encrypt the content key", e))?;
    let signature = clock::signer(DEFAULT_PROFILE.clone())
        .with_signing_key(node_key)
        .sign_detached(session_key.export_bytes(), DataEncoding::Armored)
        .map_err(|e| CryptoError::encrypt("sign the content key", e))?;
    Ok(NewContentKey {
        key_packet: BASE64.encode(key_packet),
        armored_signature: String::from_utf8(signature)
            .map_err(|e| CryptoError::encrypt("sign the content key", e))?,
        key: ContentKey(session_key),
    })
}

/// Decrypts a file's content key. Its signature is by the node key (older
/// clients: the address key, pass those in `other_signers`).
pub fn decrypt_content_key(
    key_packet: &str,
    armored_signature: Option<&str>,
    node_key: &PrivateKey,
    other_signers: &[PublicKey],
) -> Result<Verified<ContentKey>, CryptoError> {
    caught("content key", || {
        let packet = BASE64
            .decode(key_packet)
            .map_err(|e| CryptoError::invalid("content key packet", e))?;
        let session_key = Decryptor::new(HAZARD_AEAD_PROFILE.clone())
            .with_decryption_key(node_key)
            .decrypt_session_key(&packet)
            .map_err(|e| CryptoError::decrypt("content key", e))?;
        let verification = match armored_signature {
            None => Verification::NotSigned,
            Some(signature) => {
                let mut keys = vec![node_key.as_public_key()];
                keys.extend(other_signers);
                let result = Verifier::new(DEFAULT_PROFILE.clone())
                    .with_verification_keys(keys)
                    .verify_detached(
                        session_key.export_bytes(),
                        signature.as_bytes(),
                        DataEncoding::Armored,
                    );
                Verification::from_result(&result)
            }
        };
        Ok(Verified {
            value: ContentKey(session_key),
            verification,
        })
    })
}

/// Encrypts one block (at most 4 MiB) with the content key, signed by `signer`
/// (the address key); the signature is itself encrypted with the node key and
/// content key, as the SDK does.
pub fn encrypt_block(
    data: &[u8],
    content_key: &ContentKey,
    node_key: &PrivateKey,
    signer: &PrivateKey,
) -> Result<EncryptedBlock, CryptoError> {
    let message = clock::encryptor(HAZARD_AEAD_PROFILE.clone())
        .with_session_key(&content_key.0)
        .with_aead_chunk_size(content_chunk_size())
        .with_signing_key(signer)
        .using_detached_signature(false)
        .encrypt(data)
        .map_err(|e| CryptoError::encrypt("encrypt a block", e))?;
    let signature = message
        .detached_signature()
        .ok_or_else(|| CryptoError::encrypt("sign a block", "no signature produced"))?
        .unarmored()
        .map_err(|e| CryptoError::encrypt("sign a block", e))?;
    let enc_signature = clock::encryptor(HAZARD_AEAD_PROFILE.clone())
        .with_session_key(&content_key.0)
        .with_encryption_key(node_key.as_public_key())
        .encrypt(&signature)
        .and_then(|m| m.armor())
        .map_err(|e| CryptoError::encrypt("encrypt a block signature", e))?;
    let encrypted = message
        .as_data_packet()
        .map_err(|e| CryptoError::encrypt("encrypt a block", e))?
        .to_vec();
    Ok(EncryptedBlock {
        hash: block_hash(&encrypted),
        data: encrypted,
        enc_signature: String::from_utf8(enc_signature)
            .map_err(|e| CryptoError::encrypt("encrypt a block signature", e))?,
    })
}

/// Decrypts one block, wiped once dropped. Block signatures aren't checked:
/// the manifest signature covers the content (the SDK does the same).
pub fn decrypt_block(
    encrypted: &[u8],
    content_key: &ContentKey,
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    caught("block", || {
        Decryptor::new(HAZARD_AEAD_PROFILE.clone())
            .with_session_key(&content_key.0)
            .decrypt(encrypted, DataEncoding::Unarmored)
            .map(|d| Zeroizing::new(d.data))
            .map_err(|e| CryptoError::decrypt("block", e))
    })
}

/// Encrypts a thumbnail with the content key. Unlike a block's, its signature
/// is inside (SDK `encryptThumbnailBlock`).
pub fn encrypt_thumbnail(
    data: &[u8],
    content_key: &ContentKey,
    signer: &PrivateKey,
) -> Result<Vec<u8>, CryptoError> {
    let failed = |e| CryptoError::encrypt("encrypt a thumbnail", e);
    let message = clock::encryptor(HAZARD_AEAD_PROFILE.clone())
        .with_session_key(&content_key.0)
        .with_signing_key(signer)
        .encrypt(data)
        .map_err(failed)?;
    Ok(message.as_data_packet().map_err(failed)?.to_vec())
}

/// Decrypts a thumbnail. Its hash is part of the manifest, but the manifest
/// isn't at hand when only the thumbnail is fetched, so its own signature is
/// checked against `signers`.
pub fn decrypt_thumbnail(
    encrypted: &[u8],
    content_key: &ContentKey,
    signers: &[PublicKey],
) -> Result<Verified<Vec<u8>>, CryptoError> {
    caught("thumbnail", || {
        let decrypted = Decryptor::new(HAZARD_AEAD_PROFILE.clone())
            .with_session_key(&content_key.0)
            .with_verification_keys(signers)
            .decrypt(encrypted, DataEncoding::Unarmored)
            .map_err(|e| CryptoError::decrypt("thumbnail", e))?;
        Ok(Verified {
            verification: Verification::from_result(&decrypted.verification_result),
            value: decrypted.data,
        })
    })
}

/// SHA-256 of an encrypted block.
#[must_use]
pub fn block_hash(encrypted: &[u8]) -> [u8; 32] {
    Sha256::digest(encrypted).into()
}

/// The block verification token: the server's code XOR the encrypted block's
/// first bytes, zero-padded (SDK `verifyBlock`, C# `VerificationToken.Create`).
#[must_use]
pub fn verification_token(verification_code: &[u8], encrypted: &[u8]) -> Vec<u8> {
    verification_code
        .iter()
        .enumerate()
        .map(|(i, code)| code ^ encrypted.get(i).copied().unwrap_or(0))
        .collect()
}

/// The manifest: block hashes in index order, concatenated.
#[must_use]
pub fn manifest(block_hashes: &[[u8; 32]]) -> Vec<u8> {
    block_hashes.concat()
}

/// Signs the manifest with the address key (armored, detached).
pub fn sign_manifest(manifest: &[u8], signer: &PrivateKey) -> Result<String, CryptoError> {
    let signature = clock::signer(DEFAULT_PROFILE.clone())
        .with_signing_key(signer)
        .sign_detached(manifest, DataEncoding::Armored)
        .map_err(|e| CryptoError::encrypt("sign the manifest", e))?;
    String::from_utf8(signature).map_err(|e| CryptoError::encrypt("sign the manifest", e))
}

/// Checks the manifest signature with the uploader's keys.
#[must_use]
pub fn verify_manifest(
    manifest: &[u8],
    armored_signature: &str,
    keys: &[PublicKey],
) -> Verification {
    caught_or(
        || {
            let result = Verifier::new(DEFAULT_PROFILE.clone())
                .with_verification_keys(keys)
                .verify_detached(
                    manifest,
                    armored_signature.as_bytes(),
                    DataEncoding::Armored,
                );
            Verification::from_result(&result)
        },
        || Verification::Invalid(panicked()),
    )
}
