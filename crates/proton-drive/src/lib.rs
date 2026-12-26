//! Proton Drive operations on top of `proton-api` and `proton-crypto`: open the drive,
//! list folders with decrypted names, create folders, upload and download files,
//! rename, move, trash and restore.
//!
//! The flows follow Proton's Drive SDK (`ProtonDriveClient`); docs/apis/proton.md lists
//! the calls each one makes. Decrypted keys are cached per link so walking the
//! tree never re-fetches them, and every change builds its result locally
//! instead of reading it back.

mod changes;
mod computers;
mod download;
mod drive;
mod error;
mod mime;
mod node;
mod read;
mod sharing;
mod thumbnails;
mod upload;
mod versions;

pub use changes::ItemResult;
pub use computers::Computer;
pub use download::{Downloaded, Resume};
pub use drive::{DetailsSource, Drive, Listing};
pub use error::DriveError;
pub use node::{Node, NodeType, Revision};
pub use proton_api::{ComputerSystem, Role, SharedWithMe};
pub use proton_crypto::Verification;
pub use read::FileReader;
pub use sharing::{
    Access, Letter, LinkSettings, Person, ReceivedInvitation, SavedLink, SharedLink, Sharing,
};
pub use upload::{BLOCK_SIZE, FileContent};
pub use versions::Version;
