//! Mails, their files, and contacts.
//!
//! Recipes from Proton's web app: `messageExport.ts` (drafts), `sendEncrypt.ts`
//! and `sendSubPackages.ts` (sending), `messageDecrypt.ts` (reading) and
//! `contacts/encrypt.ts`; and from Proton Mail Bridge's `go-proton-api`
//! (`message_send_types.go`).

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_rpgp::{
    AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Decryptor, EncryptedMessage,
    ExternalDetachedSignature, PrivateKey, PublicKey, SessionKey, Verifier,
};

use crate::caught::{caught, caught_or, panicked};
use crate::clock;
use crate::node::utf8;
use crate::{CryptoError, Verification, Verified};

/// A mail encrypted once, for all who get it in the same form.
#[derive(Clone, Debug)]
pub struct SealedMail {
    /// Opens it. Each reader gets this, encrypted to them.
    pub key: SessionKey,
    /// The mail, encrypted and signed (base64).
    pub body: String,
}

/// A file for a draft, encrypted.
#[derive(Clone, Debug)]
pub struct SealedFile {
    /// Its key, encrypted to the address.
    pub key_packets: Vec<u8>,
    /// Its content.
    pub data_packet: Vec<u8>,
    /// The address's signature over the content.
    pub signature: Vec<u8>,
}

/// What lets someone without a Proton account open a mail with a password.
#[derive(Clone, Debug)]
pub struct MailPassword {
    /// Something random…
    pub token: String,
    /// … and the same, encrypted with the password (armored).
    pub encrypted_token: String,
    /// Lets Proton check the password without knowing it (base64).
    pub verifier: String,
    /// Its salt (base64).
    pub salt: String,
}

fn armored(message: &EncryptedMessage, what: &'static str) -> Result<String, CryptoError> {
    let bytes = message.armor().map_err(|e| CryptoError::encrypt(what, e))?;
    utf8(bytes, what)
}

/// Encrypts a mail to one's own address and signs it, to keep it as a draft.
pub fn encrypt_mail(text: &str, key: &PrivateKey) -> Result<String, CryptoError> {
    let message = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(key.as_public_key())
        .with_signing_key(key)
        .as_utf8()
        .encrypt(text.as_bytes())
        .map_err(|e| CryptoError::encrypt("encrypt a mail", e))?;
    armored(&message, "encrypt a mail")
}

/// Opens a mail with the keys of the address it came to, and checks who signed
/// it. Without `senders` a signature can't be checked, and counts as invalid.
pub fn decrypt_mail(
    armored: &str,
    keys: &[PrivateKey],
    senders: &[PublicKey],
) -> Result<Verified<Vec<u8>>, CryptoError> {
    caught("mail", || {
        let opened = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .with_verification_keys(senders)
            .decrypt(armored.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt("mail", e))?;
        Ok(Verified {
            verification: Verification::from_result(&opened.verification_result),
            value: opened.data,
        })
    })
}

/// Encrypts a mail for sending and signs it. Nobody can read it before they get
/// its key.
pub fn seal_mail(text: &str, signer: &PrivateKey) -> Result<SealedMail, CryptoError> {
    let failed = |e| CryptoError::encrypt("encrypt a mail", e);
    let key = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(signer.as_public_key())
        .generate_session_key()
        .map_err(failed)?;
    let message = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_session_key(&key)
        .with_signing_key(signer)
        .as_utf8()
        .encrypt(text.as_bytes())
        .map_err(failed)?;
    let body = BASE64.encode(message.as_data_packet().map_err(failed)?);
    Ok(SealedMail { key, body })
}

/// The key of a mail or file, for one reader (base64).
pub fn key_for_reader(key: &SessionKey, reader: &PublicKey) -> Result<String, CryptoError> {
    clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(reader)
        .encrypt_session_key(key)
        .map(|packet| BASE64.encode(packet))
        .map_err(|e| CryptoError::encrypt("encrypt a mail's key", e))
}

/// The key of a mail or file, for whoever knows the password (base64).
pub fn key_for_password(key: &SessionKey, password: &str) -> Result<String, CryptoError> {
    clock::encryptor(DEFAULT_PROFILE.clone())
        .with_passphrase(password.as_bytes())
        .encrypt_session_key(key)
        .map(|packet| BASE64.encode(packet))
        .map_err(|e| CryptoError::encrypt("encrypt a mail's key", e))
}

/// The key itself (base64), for Proton to send a mail unencrypted.
#[must_use]
pub fn open_key(key: &SessionKey) -> String {
    BASE64.encode(key.export_bytes().as_ref())
}

/// Prepares a password for readers without a Proton account. `modulus` is
/// Proton's signed SRP modulus; its signature is checked by `proton-srp`.
pub fn lock_mail(password: &str, modulus: &str) -> Result<MailPassword, CryptoError> {
    let token = BASE64.encode(rand::random::<[u8; 32]>());
    let encrypted = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_passphrase(password.as_bytes())
        .as_utf8()
        .encrypt(token.as_bytes())
        .map_err(|e| CryptoError::encrypt("lock a mail", e))?;
    let verifier = proton_srp::SRPAuth::generate_verifier_with_pgp(password, None, modulus)
        .map_err(|e| CryptoError::encrypt("make a mail's verifier", e))?;
    Ok(MailPassword {
        token,
        encrypted_token: armored(&encrypted, "lock a mail")?,
        verifier: BASE64.encode(verifier.verifier),
        salt: BASE64.encode(verifier.salt),
    })
}

/// Encrypts a file for a draft and signs it.
pub fn seal_file(content: &[u8], key: &PrivateKey) -> Result<SealedFile, CryptoError> {
    let failed = |e| CryptoError::encrypt("encrypt a file", e);
    let message = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(key.as_public_key())
        .encrypt(content)
        .map_err(failed)?;
    let signature = clock::signer(DEFAULT_PROFILE.clone())
        .with_signing_key(key)
        .sign_detached(content, DataEncoding::Unarmored)
        .map_err(|e| CryptoError::encrypt("sign a file", e))?;
    Ok(SealedFile {
        key_packets: message.as_key_packets().map_err(failed)?.to_vec(),
        data_packet: message.as_data_packet().map_err(failed)?.to_vec(),
        signature,
    })
}

/// The key of a file, from its packets (base64) and the address's keys.
pub fn file_key(packets: &str, keys: &[PrivateKey]) -> Result<SessionKey, CryptoError> {
    let packets = BASE64
        .decode(packets)
        .map_err(|e| CryptoError::invalid("file key", e))?;
    caught("file key", || {
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .decrypt_session_key(&packets)
            .map_err(|e| CryptoError::decrypt("file key", e))
    })
}

/// Opens a file, and checks its signature (armored) if there is one.
pub fn open_file(
    data_packet: &[u8],
    key: &SessionKey,
    signature: Option<&str>,
    senders: &[PublicKey],
) -> Result<Verified<Vec<u8>>, CryptoError> {
    let opened = caught("file", || {
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_session_key(key)
            .decrypt(data_packet, DataEncoding::Unarmored)
            .map_err(|e| CryptoError::decrypt("file", e))
    })?;
    Ok(Verified {
        verification: match signature {
            Some(signature) => verify_signature(&opened.data, signature, senders),
            None => Verification::NotSigned,
        },
        value: opened.data,
    })
}

/// Checks a signature (armored) that came beside what it signs.
#[must_use]
pub fn verify_signature(data: &[u8], signature: &str, keys: &[PublicKey]) -> Verification {
    caught_or(
        || {
            let result = Verifier::new(DEFAULT_PROFILE.clone())
                .with_verification_keys(keys)
                .verify_detached(data, signature.as_bytes(), DataEncoding::Armored);
            Verification::from_result(&result)
        },
        || Verification::Invalid(panicked()),
    )
}

/// Signs part of a contact with the user's key (armored).
pub fn sign_card(card: &str, key: &PrivateKey) -> Result<String, CryptoError> {
    let signature = clock::signer(DEFAULT_PROFILE.clone())
        .with_signing_key(key)
        .as_utf8()
        .sign_detached(card.as_bytes(), DataEncoding::Armored)
        .map_err(|e| CryptoError::encrypt("sign a contact", e))?;
    utf8(signature, "contact signature")
}

/// Encrypts part of a contact to the user's key, and signs it. Both armored.
pub fn encrypt_card(card: &str, key: &PrivateKey) -> Result<(String, String), CryptoError> {
    let message = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(key.as_public_key())
        .as_utf8()
        .encrypt(card.as_bytes())
        .map_err(|e| CryptoError::encrypt("encrypt a contact", e))?;
    Ok((
        armored(&message, "encrypt a contact")?,
        sign_card(card, key)?,
    ))
}

/// Opens part of a contact, and checks that the user signed it.
pub fn decrypt_card(
    armored: &str,
    signature: Option<&str>,
    keys: &[PrivateKey],
) -> Result<Verified<Vec<u8>>, CryptoError> {
    caught("contact", || {
        let public = keys.iter().map(AsPublicKeyRef::as_public_key);
        let mut decryptor = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .with_verification_keys(public);
        if let Some(signature) = signature {
            decryptor = decryptor.with_external_detached_signature(
                ExternalDetachedSignature::new_unencrypted(
                    signature.as_bytes(),
                    DataEncoding::Armored,
                ),
            );
        }
        let opened = decryptor
            .decrypt(armored.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt("contact", e))?;
        Ok(Verified {
            verification: Verification::from_result(&opened.verification_result),
            value: opened.data,
        })
    })
}

/// A public key to attach to a mail, or to keep with a contact (armored).
pub fn export_public_key(key: &PublicKey) -> Result<String, CryptoError> {
    let armored = key
        .export(DataEncoding::Armored)
        .map_err(|e| CryptoError::encrypt("write a public key", e))?;
    utf8(armored, "public key")
}

/// Reads a public key that isn't armored.
pub fn import_public_key_bytes(bytes: &[u8]) -> Result<PublicKey, CryptoError> {
    caught("public key", || {
        PublicKey::import(bytes, DataEncoding::Unarmored)
            .map_err(|e| CryptoError::invalid("public key", e))
    })
}

/// A public key as bytes, as contacts keep it.
pub fn public_key_bytes(key: &PublicKey) -> Result<Vec<u8>, CryptoError> {
    key.export(DataEncoding::Unarmored)
        .map_err(|e| CryptoError::encrypt("write a public key", e))
}

/// The fingerprint, for people to compare.
#[must_use]
pub fn fingerprint(key: &PublicKey) -> String {
    use proton_rpgp::AccessKeyInfo;
    key.fingerprint().to_string().to_uppercase()
}

/// Whether something can be encrypted to this key now: it isn't revoked or
/// expired, and is made for it.
#[must_use]
pub fn can_encrypt_to(key: &PublicKey) -> bool {
    use proton_rpgp::{AccessKeyInfo, CheckUnixTime};
    key.check_can_encrypt(&DEFAULT_PROFILE, CheckUnixTime::enable_now())
        .is_ok()
}
