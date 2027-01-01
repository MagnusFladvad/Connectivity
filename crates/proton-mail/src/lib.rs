//! One Proton account's mail: what `proton-api` calls and `proton-crypto`
//! encrypts, put together the way Proton's own apps do it.
//!
//! Texts are handed out as they came. Whoever shows HTML has to clean it first.

mod compose;
mod contacts;
mod error;
mod mailbox;
mod mime;
mod people;
mod read;
mod send;
pub mod sieve;
mod vcard;

pub use compose::{Draft, FileForDraft, MAX_FILES_SIZE};
pub use contacts::{Suggestion, TrustedKey};
pub use error::MailError;
pub use mailbox::{Mailbox, OwnAddress};
pub use mime::plain;
pub use people::Protection;
pub use read::{FileId, MailFile, OpenedMail, Security, Text, file_of, files_of};
pub use send::{Password, SendOptions};
