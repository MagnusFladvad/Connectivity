//! A decrypted file or folder.

use std::time::{SystemTime, UNIX_EPOCH};

use proton_api::{LinkId, LinkState, RevisionId, Thumbnail};
use proton_crypto::Verification;

/// File or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeType {
    /// A folder.
    Folder,
    /// A file.
    File,
}

/// A file's current version, from its decrypted extended attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    /// Revision ID.
    pub id: RevisionId,
    /// Plain size, if the uploader recorded it.
    pub size: Option<u64>,
    /// Modification time (Unix seconds), if recorded.
    pub modification_time: Option<i64>,
    /// SHA1 of the content (lowercase hex), if recorded.
    pub sha1: Option<String>,
    /// Plain size of each block, if recorded.
    pub block_sizes: Option<Vec<u64>>,
    /// Bytes stored on Proton.
    pub encrypted_size: u64,
    /// Who uploaded it.
    pub signature_email: Option<String>,
    /// Whether the attributes' signature checked out.
    pub attributes_verified: Verification,
    /// Small pictures of the content, made by Proton's apps.
    pub thumbnails: Vec<Thumbnail>,
}

/// A decrypted file or folder.
#[derive(Clone, Debug)]
pub struct Node {
    /// Link ID.
    pub link_id: LinkId,
    /// Parent folder; `None` for the root.
    pub parent_id: Option<LinkId>,
    /// File or folder.
    pub node_type: NodeType,
    /// Draft, active or trashed.
    pub state: LinkState,
    /// Decrypted name.
    pub name: String,
    /// Whether the name's signature checked out.
    pub name_verified: Verification,
    /// Whether the node key's signature checked out.
    pub key_verified: Verification,
    /// Lookup hash of the name in its parent.
    pub name_hash: Option<String>,
    /// MIME type (Proton Docs: `application/vnd.proton.doc`).
    pub mime_type: Option<String>,
    /// Unix time it was created on Proton.
    pub create_time: i64,
    /// Unix time Proton last saw it change.
    pub modify_time: i64,
    /// Unix time it was trashed, if it is.
    pub trash_time: Option<i64>,
    /// The current version, for files.
    pub revision: Option<Revision>,
    /// Whether it is shared by link or with people.
    pub shared: bool,
}

impl Node {
    /// A node Connectivity just made, built locally instead of read back. Its times
    /// are this machine's clock until Proton's own come in with the next listing.
    pub(crate) fn created(
        link_id: LinkId,
        parent_id: LinkId,
        name: String,
        name_hash: String,
        file: Option<(String, Revision)>,
    ) -> Self {
        let now = unix_time(SystemTime::now()).0;
        let (node_type, mime_type, revision) = match file {
            Some((mime_type, revision)) => (NodeType::File, Some(mime_type), Some(revision)),
            None => (NodeType::Folder, None, None),
        };
        Self {
            link_id,
            parent_id: Some(parent_id),
            node_type,
            state: LinkState::Active,
            name,
            name_verified: Verification::Valid,
            key_verified: Verification::Valid,
            name_hash: Some(name_hash),
            mime_type,
            create_time: now,
            modify_time: now,
            trash_time: None,
            revision,
            shared: false,
        }
    }

    /// Whether this is a folder.
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.node_type == NodeType::Folder
    }

    /// Size in bytes: the recorded plain size, else 0 for folders.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.revision.as_ref().and_then(|r| r.size).unwrap_or(0)
    }

    /// Whether it's a Proton Doc or Sheet (opened in the browser).
    #[must_use]
    pub fn is_proton_doc(&self) -> bool {
        matches!(
            self.mime_type.as_deref(),
            Some("application/vnd.proton.doc" | "application/vnd.proton.sheet")
        )
    }
}

/// Unix seconds and nanoseconds; times before 1970 count as 1970.
pub(crate) fn unix_time(time: SystemTime) -> (i64, u32) {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    (
        i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
        since.subsec_nanos(),
    )
}
