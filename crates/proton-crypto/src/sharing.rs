//! Sharing with people and by link.
//!
//! Recipes from Proton's Drive SDK, `crypto/driveCrypto.ts` (`encryptInvitation`,
//! `acceptInvitation`, `encryptExternalInvitation`,
//! `encryptPublicLinkPasswordAndSessionKey`, `decryptKeyWithSrpPassword`) and
//! `internal/sharing/cryptoService.ts` (`generateShareKeys`).

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_rpgp::{
    AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Decryptor, EncryptedMessage, Encryptor,
    KeyGenerator, LockedPrivateKey, PrivateKey, PublicKey, SessionKey, SignatureContext, Signer,
    VerificationContext, Verifier,
};
use rand::Rng;
use rand::distr::Alphanumeric;

use crate::caught::{caught, caught_or, panicked};
use crate::node::{KEY_EMAIL, KEY_NAME, encrypt_passphrase_to, random_passphrase, utf8};
use crate::{CryptoError, Secret, Verification, key_passphrase};

/// What an invitation's signature is for (SDK `SIGNING_CONTEXTS`).
const INVITER: &str = "drive.share-member.inviter";
/// The same, for someone without a Proton account.
const EXTERNAL_INVITER: &str = "drive.share-member.external-invitation";
/// What the signature of whoever accepts is for.
const MEMBER: &str = "drive.share-member.member";

/// Length of the password in a public link. A password the user chose is added
/// after it, so the two can be told apart by position.
pub const LINK_PASSWORD_LENGTH: usize = 12;

/// The keys of a new share, ready to send.
#[derive(Clone, Debug)]
pub struct NewShare {
    /// `ShareKey`: the armored key, locked with the passphrase.
    pub armored_key: String,
    /// `SharePassphrase`, encrypted to the item's key and the address key.
    pub armored_passphrase: String,
    /// `SharePassphraseSignature`.
    pub armored_passphrase_signature: String,
    /// `PassphraseKeyPacket`: opens the item's passphrase with the share key.
    pub passphrase_key_packet: String,
    /// `NameKeyPacket`: opens the item's name with the share key.
    pub name_key_packet: String,
    /// Opens the share's passphrase; this is what invitations hand over.
    pub session_key: SessionKey,
}

/// An invitation's secret part.
#[derive(Clone, Debug)]
pub struct Invitation {
    /// `KeyPacket`: the share's session key, encrypted to the invited person.
    pub key_packet: String,
    /// `KeyPacketSignature`, by the inviting address.
    pub signature: String,
}

/// The secret parts of a public link.
#[derive(Clone, Debug)]
pub struct LinkLock {
    /// `Password`: the whole password, encrypted to the owner's address key so
    /// that the owner can show the link again.
    pub armored_password: String,
    /// `SharePassphraseKeyPacket`: the share's session key, locked with the password.
    pub share_key_packet: String,
    /// `SharePasswordSalt`.
    pub share_password_salt: String,
    /// `SRPVerifier`: lets Proton check the password without knowing it.
    pub verifier: String,
    /// `UrlPasswordSalt`.
    pub verifier_salt: String,
}

fn signature_context(value: &str) -> SignatureContext {
    SignatureContext::new(value.to_owned(), true)
}

fn unbase64(value: &str, what: &'static str) -> Result<Vec<u8>, CryptoError> {
    BASE64
        .decode(value)
        .map_err(|e| CryptoError::invalid(what, e))
}

fn packet_for(session_key: &SessionKey, key: &PublicKey) -> Result<Vec<u8>, CryptoError> {
    Encryptor::new(DEFAULT_PROFILE.clone())
        .with_encryption_key(key)
        .encrypt_session_key(session_key)
        .map_err(|e| CryptoError::encrypt("encrypt a session key", e))
}

fn sign_for(data: &[u8], signer: &PrivateKey, context: &str) -> Result<String, CryptoError> {
    Signer::new(DEFAULT_PROFILE.clone())
        .with_signing_key(signer)
        .with_signature_context(signature_context(context))
        .sign_detached(data, DataEncoding::Unarmored)
        .map(|signature| BASE64.encode(signature))
        .map_err(|e| CryptoError::encrypt("sign an invitation", e))
}

fn check_for(data: &[u8], signature: &str, keys: &[PublicKey], context: &str) -> Verification {
    let Ok(signature) = BASE64.decode(signature) else {
        return Verification::Invalid("the signature isn't base64".to_owned());
    };
    caught_or(
        || {
            let context = VerificationContext::new_required(context.to_owned());
            let result = Verifier::new(DEFAULT_PROFILE.clone())
                .with_verification_keys(keys)
                .with_verification_context(&context)
                .verify_detached(data, &signature, DataEncoding::Unarmored);
            Verification::from_result(&result)
        },
        || Verification::Invalid(panicked()),
    )
}

/// Makes the key of a new share for an item. It is encrypted to the item's own
/// key, so whoever manages the item manages the share, and to the address key.
pub fn generate_share(
    node_key: &PrivateKey,
    node_passphrase_session: &SessionKey,
    name_session: &SessionKey,
    address_key: &PrivateKey,
) -> Result<NewShare, CryptoError> {
    let passphrase = random_passphrase();
    let key = KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id(KEY_NAME, KEY_EMAIL)
        .generate()
        .map_err(|e| CryptoError::encrypt("generate a share key", e))?;
    let armored_key = key
        .export(
            &DEFAULT_PROFILE,
            passphrase.as_bytes(),
            DataEncoding::Armored,
        )
        .map_err(|e| CryptoError::encrypt("lock the share key", e))?;
    let recipients = [node_key.as_public_key(), address_key.as_public_key()];
    let session_key = Encryptor::new(DEFAULT_PROFILE.clone())
        .with_encryption_keys(recipients)
        .generate_session_key()
        .map_err(|e| CryptoError::encrypt("make a share session key", e))?;
    let (armored_passphrase, armored_passphrase_signature) = encrypt_passphrase_to(
        passphrase.as_bytes(),
        &session_key,
        &recipients,
        address_key,
    )?;
    Ok(NewShare {
        armored_key: utf8(armored_key, "share key")?,
        armored_passphrase,
        armored_passphrase_signature,
        passphrase_key_packet: BASE64
            .encode(packet_for(node_passphrase_session, key.as_public_key())?),
        name_key_packet: BASE64.encode(packet_for(name_session, key.as_public_key())?),
        session_key,
    })
}

/// The session key of a share's passphrase, opened with any of `keys`.
pub fn share_session_key(
    armored_passphrase: &str,
    keys: &[PrivateKey],
) -> Result<SessionKey, CryptoError> {
    caught("share passphrase", || {
        let message = EncryptedMessage::from_armor(armored_passphrase.as_bytes())
            .map_err(|e| CryptoError::invalid("share passphrase", e))?;
        let packets = message
            .as_key_packets()
            .map_err(|e| CryptoError::invalid("share passphrase", e))?;
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .decrypt_session_key(packets)
            .map_err(|e| CryptoError::decrypt("share passphrase", e))
    })
}

/// Encrypts a share's session key to `invitee` and signs it as `signer`.
pub fn encrypt_invitation(
    session_key: &SessionKey,
    invitee: &PublicKey,
    signer: &PrivateKey,
) -> Result<Invitation, CryptoError> {
    let packet = packet_for(session_key, invitee)?;
    Ok(Invitation {
        signature: sign_for(&packet, signer, INVITER)?,
        key_packet: BASE64.encode(packet),
    })
}

/// Checks who made an invitation.
#[must_use]
pub fn verify_invitation(
    key_packet: &str,
    signature: &str,
    inviter_keys: &[PublicKey],
) -> Verification {
    match BASE64.decode(key_packet) {
        Ok(packet) => check_for(&packet, signature, inviter_keys, INVITER),
        Err(_) => Verification::Invalid("the key packet isn't base64".to_owned()),
    }
}

/// Accepts an invitation: opens its key packet with the invited address's
/// `keys` and signs what is in it (`SessionKeySignature`).
pub fn accept_invitation(
    key_packet: &str,
    keys: &[PrivateKey],
    signer: &PrivateKey,
) -> Result<String, CryptoError> {
    let packet = unbase64(key_packet, "invitation")?;
    let session_key = caught("invitation", || {
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .decrypt_session_key(&packet)
            .map_err(|e| CryptoError::decrypt("invitation", e))
    })?;
    sign_for(session_key.export_bytes().as_ref(), signer, MEMBER)
}

fn external_payload(email: &str, session_key: &SessionKey) -> String {
    format!(
        "{email}|{}",
        BASE64.encode(session_key.export_bytes().as_ref())
    )
}

/// Signs an invitation for someone who has no Proton account yet. The key is
/// handed over later, once they have one.
pub fn sign_external_invitation(
    session_key: &SessionKey,
    invitee_email: &str,
    inviter: &PrivateKey,
) -> Result<String, CryptoError> {
    let payload = external_payload(invitee_email, session_key);
    sign_for(payload.as_bytes(), inviter, EXTERNAL_INVITER)
}

/// Checks who made an invitation for someone without a Proton account.
#[must_use]
pub fn verify_external_invitation(
    session_key: &SessionKey,
    invitee_email: &str,
    signature: &str,
    inviter_keys: &[PublicKey],
) -> Verification {
    let payload = external_payload(invitee_email, session_key);
    check_for(
        payload.as_bytes(),
        signature,
        inviter_keys,
        EXTERNAL_INVITER,
    )
}

/// A new random password for a public link (letters and digits).
#[must_use]
pub fn new_link_password() -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(LINK_PASSWORD_LENGTH)
        .map(char::from)
        .collect()
}

/// Locks a public link with `password`. `modulus` is Proton's signed SRP
/// modulus; its signature is checked by `proton-srp`.
pub fn lock_link(
    password: &str,
    session_key: &SessionKey,
    address_key: &PrivateKey,
    modulus: &str,
) -> Result<LinkLock, CryptoError> {
    let salt = BASE64.encode(rand::random::<[u8; 16]>());
    let passphrase = key_passphrase(password, &salt)?;
    let share_key_packet = Encryptor::new(DEFAULT_PROFILE.clone())
        .with_passphrase(passphrase.as_bytes())
        .encrypt_session_key(session_key)
        .map_err(|e| CryptoError::encrypt("lock a link", e))?;
    let verifier = proton_srp::SRPAuth::generate_verifier_with_pgp(password, None, modulus)
        .map_err(|e| CryptoError::encrypt("make a link's verifier", e))?;
    Ok(LinkLock {
        armored_password: encrypt_link_password(password, address_key)?,
        share_key_packet: BASE64.encode(share_key_packet),
        share_password_salt: salt,
        verifier: BASE64.encode(verifier.verifier),
        verifier_salt: BASE64.encode(verifier.salt),
    })
}

/// Encrypts the whole password of a public link to an address key, so that the
/// account can show the link again.
pub fn encrypt_link_password(
    password: &str,
    address_key: &PrivateKey,
) -> Result<String, CryptoError> {
    let failed = |e| CryptoError::encrypt("encrypt a link's password", e);
    let armored = Encryptor::new(DEFAULT_PROFILE.clone())
        .with_encryption_key(address_key.as_public_key())
        .encrypt(password.as_bytes())
        .and_then(|message| message.armor())
        .map_err(failed)?;
    utf8(armored, "link password")
}

/// Reads a public link's whole password back with the owner's address keys.
pub fn decrypt_link_password(
    armored_password: &str,
    keys: &[PrivateKey],
) -> Result<Secret, CryptoError> {
    caught("link password", || {
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_keys(keys)
            .decrypt(armored_password.as_bytes(), DataEncoding::Armored)
            .map(|decrypted| Secret::new(decrypted.data))
            .map_err(|e| CryptoError::decrypt("link password", e))
    })
}

/// Opens the share behind a public link with the link's whole password.
pub fn open_with_link_password(
    password: &str,
    salt: &str,
    armored_key: &str,
    armored_passphrase: &str,
) -> Result<PrivateKey, CryptoError> {
    let key_password = key_passphrase(password, salt)?;
    caught("shared link", || {
        let passphrase = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_passphrase(key_password.as_bytes())
            .decrypt(armored_passphrase.as_bytes(), DataEncoding::Armored)
            .map(|decrypted| Secret::new(decrypted.data))
            .map_err(|e| CryptoError::decrypt("shared link", e))?;
        LockedPrivateKey::import(armored_key.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::invalid("share key", e))?
            .unlock(passphrase.as_bytes(), proton_rpgp::KeyLock::Expected)
            .map_err(|e| CryptoError::decrypt("share key", e))
    })
}
