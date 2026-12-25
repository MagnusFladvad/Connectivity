//! Calendars: their keys, and the parts an event is made of.
//!
//! Recipes from Proton's web app, `packages/shared/lib/calendar/crypto`
//! (`keys/calendarKeys.ts`, `encrypt.ts`) and its calendar package's
//! `decrypt.ts`. A calendar's key is locked with a passphrase that each member
//! gets encrypted to their address. An event's encrypted parts share a session
//! key, which is encrypted to the calendar's key.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_rpgp::pgp::crypto::sym::SymmetricKeyAlgorithm;
use proton_rpgp::{
    AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Decryptor, Encryptor, ExternalDetachedSignature,
    KeyGenerator, KeyLock, LockedPrivateKey, PrivateKey, PublicKey, SessionKey, Signer, Verifier,
};

use crate::caught::{caught, caught_or, panicked};
use crate::node::{random_passphrase, utf8};
use crate::{CryptoError, Secret, Verification, Verified};

/// The user ID of every calendar key: a name and no address.
const KEY_NAME: &str = "Calendar key";

/// The key of a new calendar, ready to send.
#[derive(Clone, Debug)]
pub struct NewCalendarKey {
    /// `PrivateKey`: the armored key, locked with the passphrase.
    pub armored_key: String,
    /// `Passphrase.KeyPacket`: opens the passphrase with the address key.
    pub key_packet: String,
    /// `Passphrase.DataPacket`: the encrypted passphrase.
    pub data_packet: String,
    /// `Signature`: over the passphrase, by the address key.
    pub armored_signature: String,
}

/// What Proton needs to let an address into a calendar whose key it hands out,
/// such as one of public holidays.
#[derive(Clone, Debug)]
pub struct CalendarEntry {
    /// `PassphraseKeyPacket`: opens the passphrase with the address key.
    pub key_packet: String,
    /// `Signature`: over the passphrase, by the address key.
    pub armored_signature: String,
}

/// An encrypted part of an event.
#[derive(Clone, Debug)]
pub struct EncryptedPart {
    /// `Data`: base64, without its key packet.
    pub data: String,
    /// `Signature`: over the text.
    pub armored_signature: String,
}

fn generated_session_key(key: &PublicKey) -> Result<SessionKey, CryptoError> {
    Encryptor::new(DEFAULT_PROFILE.clone())
        .with_encryption_key(key)
        .generate_session_key()
        .map_err(|e| CryptoError::encrypt("make a session key", e))
}

fn sealed(session_key: &SessionKey, key: &PublicKey) -> Result<String, CryptoError> {
    Encryptor::new(DEFAULT_PROFILE.clone())
        .with_encryption_key(key)
        .encrypt_session_key(session_key)
        .map(|packet| BASE64.encode(packet))
        .map_err(|e| CryptoError::encrypt("encrypt a session key", e))
}

/// Makes the key of a new calendar for an address.
pub fn generate_calendar_key(address_key: &PrivateKey) -> Result<NewCalendarKey, CryptoError> {
    let passphrase = random_passphrase();
    let key = KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id(KEY_NAME, "")
        .generate()
        .map_err(|e| CryptoError::encrypt("generate a calendar key", e))?;
    let armored_key = key
        .export(
            &DEFAULT_PROFILE,
            passphrase.as_bytes(),
            DataEncoding::Armored,
        )
        .map_err(|e| CryptoError::encrypt("lock the calendar key", e))?;
    let session_key = generated_session_key(address_key.as_public_key())?;
    let encrypted = encrypt_part(&passphrase, &session_key, address_key)?;
    Ok(NewCalendarKey {
        armored_key: utf8(armored_key, "calendar key")?,
        key_packet: sealed(&session_key, address_key.as_public_key())?,
        data_packet: encrypted.data,
        armored_signature: encrypted.armored_signature,
    })
}

/// Opens a calendar's passphrase with the member's address keys. Unlike an
/// event, a passphrase that the member didn't sign is refused, as in Proton's
/// web app: whoever could swap it would choose the calendar's key.
pub fn open_calendar_passphrase(
    armored_passphrase: &str,
    armored_signature: &str,
    keys: &[PrivateKey],
    signers: &[PublicKey],
) -> Result<Secret, CryptoError> {
    const WHAT: &str = "calendar passphrase";
    caught(WHAT, || {
        let signature = ExternalDetachedSignature::new_unencrypted(
            armored_signature.as_bytes(),
            DataEncoding::Armored,
        );
        let decrypted = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .with_verification_keys(signers)
            .with_external_detached_signature(signature)
            .decrypt(armored_passphrase.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt(WHAT, e))?;
        match Verification::from_result(&decrypted.verification_result) {
            Verification::Valid => Ok(Secret::new(decrypted.data)),
            Verification::NotSigned => Err(CryptoError::invalid(WHAT, "it isn't signed")),
            Verification::Invalid(reason) => Err(CryptoError::invalid(WHAT, reason)),
        }
    })
}

/// Unlocks a calendar's key with the calendar's passphrase.
pub fn unlock_calendar_key(
    armored_key: &str,
    passphrase: &Secret,
) -> Result<PrivateKey, CryptoError> {
    caught("calendar key", || {
        LockedPrivateKey::import(armored_key.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::invalid("calendar key", e))?
            .unlock(passphrase.as_bytes(), KeyLock::Expected)
            .map_err(|e| CryptoError::decrypt("calendar key", e))
    })
}

/// Lets an address into a calendar whose passphrase Proton hands out together
/// with its session key (base64, for AES-256).
pub fn enter_calendar(
    passphrase: &str,
    session_key: &str,
    address_key: &PrivateKey,
) -> Result<CalendarEntry, CryptoError> {
    let bytes = BASE64
        .decode(session_key)
        .map_err(|e| CryptoError::invalid("calendar session key", e))?;
    if bytes.len() != SymmetricKeyAlgorithm::AES256.key_size() {
        return Err(CryptoError::invalid(
            "calendar session key",
            "it isn't one for AES-256",
        ));
    }
    let session_key = SessionKey::new(&bytes, SymmetricKeyAlgorithm::AES256);
    Ok(CalendarEntry {
        key_packet: sealed(&session_key, address_key.as_public_key())?,
        armored_signature: sign_part(passphrase, address_key)?,
    })
}

/// Makes the session key of a new event's encrypted parts. The second answer
/// is `SharedKeyPacket` (or `CalendarKeyPacket`), base64.
pub fn generate_event_key(calendar_key: &PrivateKey) -> Result<(SessionKey, String), CryptoError> {
    let session_key = generated_session_key(calendar_key.as_public_key())?;
    let packet = sealed(&session_key, calendar_key.as_public_key())?;
    Ok((session_key, packet))
}

/// Encrypts an event's session key to another calendar, to move the event.
pub fn seal_event_key(
    session_key: &SessionKey,
    calendar_key: &PrivateKey,
) -> Result<String, CryptoError> {
    sealed(session_key, calendar_key.as_public_key())
}

/// Opens an event's session key with the calendar's keys, or, for
/// `AddressKeyPacket`, with the address's.
pub fn open_event_key(key_packet: &str, keys: &[PrivateKey]) -> Result<SessionKey, CryptoError> {
    caught("event key", || {
        let packet = BASE64
            .decode(key_packet)
            .map_err(|e| CryptoError::invalid("event key packet", e))?;
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .decrypt_session_key(&packet)
            .map_err(|e| CryptoError::decrypt("event key", e))
    })
}

/// Signs a part of an event that Proton may read.
pub fn sign_part(text: &str, signer: &PrivateKey) -> Result<String, CryptoError> {
    let signature = Signer::new(DEFAULT_PROFILE.clone())
        .with_signing_key(signer)
        .sign_detached(text.as_bytes(), DataEncoding::Armored)
        .map_err(|e| CryptoError::encrypt("sign an event", e))?;
    utf8(signature, "signature")
}

/// Encrypts and signs a part of an event that Proton must not read.
pub fn encrypt_part(
    text: &str,
    session_key: &SessionKey,
    signer: &PrivateKey,
) -> Result<EncryptedPart, CryptoError> {
    const WHAT: &str = "encrypt an event";
    let message = Encryptor::new(DEFAULT_PROFILE.clone())
        .with_session_key(session_key)
        .encrypt(text.as_bytes())
        .map_err(|e| CryptoError::encrypt(WHAT, e))?;
    let data = message
        .as_data_packet()
        .map_err(|e| CryptoError::encrypt(WHAT, e))?;
    Ok(EncryptedPart {
        data: BASE64.encode(data),
        armored_signature: sign_part(text, signer)?,
    })
}

/// Decrypts a part of an event.
pub fn decrypt_part(
    data: &str,
    armored_signature: Option<&str>,
    session_key: &SessionKey,
    signers: &[PublicKey],
) -> Result<Verified<String>, CryptoError> {
    let text = caught("event", || {
        let packet = BASE64
            .decode(data)
            .map_err(|e| CryptoError::invalid("event", e))?;
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_session_key(session_key)
            .decrypt(&packet, DataEncoding::Unarmored)
            .map_err(|e| CryptoError::decrypt("event", e))
            .and_then(|decrypted| utf8(decrypted.data, "event"))
    })?;
    Ok(Verified {
        verification: verify_part(&text, armored_signature, signers),
        value: text,
    })
}

/// Checks who signed a part of an event.
#[must_use]
pub fn verify_part(
    text: &str,
    armored_signature: Option<&str>,
    signers: &[PublicKey],
) -> Verification {
    let Some(signature) = armored_signature else {
        return Verification::NotSigned;
    };
    let check = |text: &str| {
        caught_or(
            || {
                let result = Verifier::new(DEFAULT_PROFILE.clone())
                    .with_verification_keys(signers)
                    .verify_detached(text.as_bytes(), signature.as_bytes(), DataEncoding::Armored);
                Verification::from_result(&result)
            },
            || Verification::Invalid(panicked()),
        )
    };
    match check(text) {
        // Old events were signed without the spaces at the ends of lines.
        Verification::Invalid(reason) => match check(&trimmed(text)) {
            Verification::Valid => Verification::Valid,
            _ => Verification::Invalid(reason),
        },
        checked => checked,
    }
}

/// The text without spaces, tabs and carriage returns at the ends of lines.
fn trimmed(text: &str) -> String {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.trim_end_matches([' ', '\t', '\r']))
        .collect();
    lines.join("\n")
}
