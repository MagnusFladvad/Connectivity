//! All of our key and `OpenPGP` work, and nothing else.
//!
//! Built on Proton's own crates: `proton-rpgp` (`OpenPGP`, pure Rust on rPGP) and
//! `proton-srp` (password hashing). Each operation follows the recipe of Proton's
//! Drive SDK; the source is named on each function and in `docs/apis/proton.md`.
//!
//! Keeping every key operation here means Proton's coming change of the Drive
//! crypto model only touches this crate.

mod account;
mod calendar;
mod caught;
mod clock;
mod content;
mod error;
mod fork;
mod mail;
mod node;
mod password;
mod secret;
mod sharing;
mod verification;
mod xattr;

pub use account::{import_public_key, key_passphrase, unlock_address_key, unlock_user_key};
pub use calendar::{
    CalendarEntry, EncryptedPart, NewCalendarKey, decrypt_part, encrypt_part, enter_calendar,
    generate_calendar_key, generate_event_key, open_calendar_passphrase, open_event_key,
    seal_event_key, sign_part, unlock_calendar_key, verify_part,
};
pub use clock::proton_said;
pub use content::{
    ContentKey, EncryptedBlock, NewContentKey, block_hash, decrypt_block, decrypt_content_key,
    decrypt_thumbnail, encrypt_block, encrypt_thumbnail, generate_content_key, manifest,
    sign_manifest, verification_token, verify_manifest,
};
pub use error::CryptoError;
pub use fork::{decrypt_fork_payload, new_fork_key};
pub use mail::{
    MailPassword, SealedFile, SealedMail, can_encrypt_to, decrypt_card, decrypt_mail, encrypt_card,
    encrypt_mail, export_public_key, file_key, fingerprint, import_public_key_bytes,
    key_for_password, key_for_reader, lock_mail, open_file, open_key, public_key_bytes, seal_file,
    seal_mail, sign_card, verify_signature,
};
pub use node::{
    NewNodeKey, NodeKeys, NodeKind, decrypt_hash_key, decrypt_name, decrypt_node_key, encrypt_name,
    encrypt_passphrase, generate_hash_key, generate_node_key, lookup_hash, name_session_key,
};
pub use password::{PasswordProof, PasswordQuestion};
pub use proton_rpgp::{AsPublicKeyRef, PrivateKey, PublicKey, SessionKey};
pub use secret::Secret;
pub use sharing::{
    Invitation, LINK_PASSWORD_LENGTH, LinkLock, NewShare, accept_invitation, decrypt_link_password,
    encrypt_invitation, encrypt_link_password, generate_share, lock_link, new_link_password,
    open_with_link_password, share_session_key, sign_external_invitation,
    verify_external_invitation, verify_invitation,
};
pub use verification::{Verification, Verified};
pub use xattr::{FileXattr, decrypt_xattr, encrypt_xattr};
