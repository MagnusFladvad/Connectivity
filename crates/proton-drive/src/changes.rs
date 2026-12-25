//! Changes to the tree: new folders, renames, moves, trash and
//! restore. Each builds its result locally instead of reading it back. Nothing
//! here deletes anything permanently.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use proton_api::{
    CopyLink, CreateFolder, LinkId, LinkResult, MOVE_BATCH, MoveItem, MoveMultiple, RenameLink,
    TRASH_BATCH,
};
use proton_crypto::{NodeKind, PrivateKey, Secret};

use crate::DriveError;
use crate::drive::{self, Drive, LinkKeys};
use crate::node::{Node, NodeType};

/// What happened to one item of a batch change.
#[derive(Debug)]
#[must_use]
pub struct ItemResult {
    /// The item.
    pub link_id: LinkId,
    /// `Ok`, or why that item wasn't changed.
    pub result: Result<(), DriveError>,
}

impl From<LinkResult> for ItemResult {
    fn from(result: LinkResult) -> Self {
        Self {
            link_id: result.link_id,
            result: result.result.map_err(DriveError::from_api),
        }
    }
}

/// One item of a move, ready to encrypt for its new parent.
struct MoveJob {
    keys: Arc<LinkKeys>,
    link_id: LinkId,
    old_parent_key: PrivateKey,
}

impl Drive {
    /// The lookup hash `name` would have in `folder`, for asking
    /// Proton whether it is free (`checkAvailableHashes`). Calls: none if the
    /// folder's keys are loaded, else those of [`Drive::load_nodes`].
    pub async fn name_hash(&self, folder: &LinkId, name: &str) -> Result<String, DriveError> {
        let keys = self.link_keys(folder).await?;
        let hash_key = keys.folder_hash_key(folder)?;
        Ok(proton_crypto::lookup_hash(name, hash_key.as_bytes()))
    }

    /// Creates a folder. A taken name fails with [`DriveError::NameTaken`].
    /// Calls: 1.
    pub async fn create_folder(&self, parent: &LinkId, name: &str) -> Result<Node, DriveError> {
        let parent_keys = self.link_keys(parent).await?;
        let parent_hash_key = parent_keys.folder_hash_key(parent)?.clone();
        let parent_key = parent_keys.keys.key.clone();
        let signer = self.signer().key.clone();
        let plain_name = name.to_owned();
        let (new, encrypted_name, hash, (armored_hash_key, hash_key)) =
            drive::blocking(move || {
                let new = proton_crypto::generate_node_key(NodeKind::Folder, &parent_key, &signer)?;
                let encrypted_name =
                    proton_crypto::encrypt_name(&plain_name, &parent_key, None, &signer)?;
                let hash = proton_crypto::lookup_hash(&plain_name, parent_hash_key.as_bytes());
                let hash_key = proton_crypto::generate_hash_key(&new.keys.key)?;
                Ok((new, encrypted_name, hash, hash_key))
            })
            .await?;
        let request = CreateFolder {
            parent_link_id: parent.clone(),
            name: encrypted_name.clone(),
            hash: hash.clone(),
            node_key: new.armored_key,
            node_passphrase: new.armored_passphrase,
            node_passphrase_signature: new.armored_passphrase_signature,
            node_hash_key: armored_hash_key,
            signature_address: self.signer().email.clone(),
            xattr: None,
        };
        let id = self
            .api()
            .create_folder(self.volume_id(), &request)
            .await
            .map_err(DriveError::from_api)?;
        self.remember(
            id.clone(),
            LinkKeys {
                parent: Some(parent.clone()),
                node_type: NodeType::Folder,
                name: name.to_owned(),
                encrypted_name,
                name_hash: Some(hash.clone()),
                keys: new.keys,
                anonymous_key: false,
                hash_key: Some(hash_key),
                content_key: None,
                content_key_packet: None,
            },
        );
        Ok(Node::created(
            id,
            parent.clone(),
            name.to_owned(),
            hash,
            None,
        ))
    }

    /// Renames a file or folder in place. If it changed on Proton since it was
    /// loaded, fails with [`DriveError::OutOfSync`]: reload and decide again.
    /// Calls: 1.
    pub async fn rename(&self, id: &LinkId, new_name: &str) -> Result<(), DriveError> {
        let keys = self.link_keys(id).await?;
        let parent = keys.parent.clone().ok_or(DriveError::IsRoot)?;
        let parent_keys = self.link_keys(&parent).await?;
        let parent_hash_key = parent_keys.folder_hash_key(&parent)?.clone();
        let parent_key = parent_keys.keys.key.clone();
        self.rename_under(id, new_name, &keys, parent_key, Some(parent_hash_key))
            .await
    }

    /// Renames an item under a parent whose keys are known. A root folder has
    /// no siblings, so no hash.
    pub(crate) async fn rename_under(
        &self,
        id: &LinkId,
        new_name: &str,
        keys: &LinkKeys,
        parent_key: PrivateKey,
        parent_hash_key: Option<Secret>,
    ) -> Result<(), DriveError> {
        let signer = self.signer().key.clone();
        let old_name = keys.encrypted_name.clone();
        let plain_name = new_name.to_owned();
        let (encrypted_name, hash) = drive::blocking(move || {
            // The SDK keeps the name's session key across renames.
            let session = proton_crypto::name_session_key(&old_name, &parent_key)?;
            let encrypted =
                proton_crypto::encrypt_name(&plain_name, &parent_key, Some(&session), &signer)?;
            Ok((
                encrypted,
                parent_hash_key.map(|key| proton_crypto::lookup_hash(&plain_name, key.as_bytes())),
            ))
        })
        .await?;
        let request = RenameLink {
            name: encrypted_name.clone(),
            hash: hash.clone(),
            name_signature_email: self.signer().email.clone(),
            original_hash: keys.name_hash.clone(),
        };
        self.api()
            .rename_link(self.volume_id(), id, &request)
            .await
            .map_err(DriveError::from_api)?;
        let mut renamed = LinkKeys::clone(keys);
        new_name.clone_into(&mut renamed.name);
        renamed.encrypted_name = encrypted_name;
        renamed.name_hash = hash;
        self.remember(id.clone(), renamed);
        Ok(())
    }

    /// Copies a file into a folder under `name`, on Proton's side: nothing of
    /// its content is read or sent, only the keys and the name, made for the
    /// new folder (the same re-encryption as a move). Returns the copy as
    /// Proton now has it. A taken name fails with [`DriveError::NameTaken`];
    /// a folder is refused with [`DriveError::NotAFile`]: Proton's call is for
    /// a single file. Calls: 1, plus 1 to read the copy back (and one for the
    /// file itself if it isn't loaded yet).
    pub async fn copy_file(
        &self,
        id: &LinkId,
        new_parent: &LinkId,
        name: &str,
    ) -> Result<Node, DriveError> {
        self.copy_file_to(id, self, new_parent, name).await
    }

    /// [`Drive::copy_file`] into a folder of another drive of the same
    /// account: out of an item someone shares with it, for example.
    pub async fn copy_file_to(
        &self,
        id: &LinkId,
        to: &Self,
        new_parent: &LinkId,
        name: &str,
    ) -> Result<Node, DriveError> {
        let keys = self.link_keys(id).await?;
        keys.file_content()?;
        let old_parent_key = match &keys.parent {
            Some(parent) => self.link_keys(parent).await?.keys.key.clone(),
            None => self.root_parent_key(id),
        };
        let target = to.link_keys(new_parent).await?;
        let target_hash_key = target.folder_hash_key(new_parent)?.clone();
        let target_key = target.keys.key.clone();
        let signer = to.signer().key.clone();
        let source = Arc::clone(&keys);
        let plain_name = name.to_owned();
        let (encrypted_name, hash, passphrase, signature) = drive::blocking(move || {
            let session = proton_crypto::name_session_key(&source.encrypted_name, &old_parent_key)?;
            let encrypted =
                proton_crypto::encrypt_name(&plain_name, &target_key, Some(&session), &signer)?;
            let (passphrase, signature) = proton_crypto::encrypt_passphrase(
                source.keys.passphrase.as_bytes(),
                &source.keys.passphrase_session_key,
                &target_key,
                &signer,
            )?;
            Ok((
                encrypted,
                proton_crypto::lookup_hash(&plain_name, target_hash_key.as_bytes()),
                passphrase,
                signature,
            ))
        })
        .await?;
        // As for a move: the signature and the address that made it go along
        // only for a key that was signed anonymously.
        let anonymous = keys.anonymous_key;
        let request = CopyLink {
            target_volume_id: to.volume_id().clone(),
            target_parent_link_id: new_parent.clone(),
            name: encrypted_name,
            hash,
            node_passphrase: passphrase,
            name_signature_email: to.signer().email.clone(),
            node_passphrase_signature: anonymous.then_some(signature),
            signature_email: anonymous.then(|| to.signer().email.clone()),
        };
        let copy = self
            .api()
            .copy_link(self.volume_id(), id, &request)
            .await
            .map_err(DriveError::from_api)?;
        let listing = to.load_nodes(std::slice::from_ref(&copy)).await?;
        listing
            .nodes
            .into_iter()
            .next()
            .ok_or(DriveError::NotFound(copy))
    }

    /// Moves items into another folder, keeping their names. Each item's
    /// result is reported separately; an item that changed on Proton meanwhile
    /// fails with [`DriveError::OutOfSync`], and a folder above `new_parent`
    /// with [`DriveError::IntoItself`]. Calls: ⌈items/100⌉, plus one
    /// details call if some items aren't loaded yet.
    pub async fn move_nodes(
        &self,
        ids: &[LinkId],
        new_parent: &LinkId,
    ) -> Result<Vec<ItemResult>, DriveError> {
        let target = self.link_keys(new_parent).await?;
        let target_hash_key = target.folder_hash_key(new_parent)?.clone();
        let target_key = target.keys.key.clone();
        let mut load_errors = self.load_uncached(ids).await?;
        // Proton refuses this too, but with the code for a changed item.
        let mut above = HashSet::new();
        let mut next = Some(new_parent.clone());
        while let Some(id) = next {
            next = self.cached(&id).and_then(|keys| keys.parent.clone());
            if !above.insert(id) {
                break;
            }
        }

        let mut results = Vec::new();
        let mut jobs = Vec::new();
        for id in ids {
            let job = match self.cached(id) {
                None => Err(load_errors
                    .remove(id)
                    .unwrap_or_else(|| DriveError::NotFound(id.clone()))),
                Some(keys) => match keys.parent.clone() {
                    None => Err(DriveError::IsRoot),
                    Some(_) if above.contains(id) => Err(DriveError::IntoItself),
                    Some(parent) => self.link_keys(&parent).await.map(|parent_keys| MoveJob {
                        keys,
                        link_id: id.clone(),
                        old_parent_key: parent_keys.keys.key.clone(),
                    }),
                },
            };
            match job {
                Ok(job) => jobs.push(job),
                Err(error) => results.push(ItemResult {
                    link_id: id.clone(),
                    result: Err(error),
                }),
            }
        }

        let signer = self.signer().key.clone();
        let (items, failed) = drive::blocking(move || {
            let mut items = Vec::new();
            let mut failed = Vec::new();
            for job in jobs {
                match move_item(&job, &target_key, target_hash_key.as_bytes(), &signer) {
                    Ok(item) => items.push((item, job.keys)),
                    Err(error) => failed.push(ItemResult {
                        link_id: job.link_id,
                        result: Err(error),
                    }),
                }
            }
            Ok((items, failed))
        })
        .await?;
        results.extend(failed);

        // A batch is all anonymously signed items or none (SDK
        // `NodeMoveOperation.MoveBatch`): only the former take `SignatureEmail`.
        let (anonymous, with_author): (Vec<_>, Vec<_>) =
            items.into_iter().partition(|(_, keys)| keys.anonymous_key);
        let batches = anonymous
            .chunks(MOVE_BATCH)
            .map(|chunk| (chunk, true))
            .chain(with_author.chunks(MOVE_BATCH).map(|chunk| (chunk, false)));
        for (chunk, anonymous) in batches {
            let request = MoveMultiple {
                parent_link_id: new_parent.clone(),
                links: chunk.iter().map(|(item, _)| item.clone()).collect(),
                name_signature_email: self.signer().email.clone(),
                signature_email: anonymous.then(|| self.signer().email.clone()),
            };
            let mut moved: HashMap<&LinkId, &(MoveItem, Arc<LinkKeys>)> = chunk
                .iter()
                .map(|entry| (&entry.0.link_id, entry))
                .collect();
            for result in self.api().move_links(self.volume_id(), &request).await? {
                if result.result.is_ok()
                    && let Some((item, keys)) = moved.remove(&result.link_id)
                {
                    let mut updated = LinkKeys::clone(keys);
                    updated.parent = Some(new_parent.clone());
                    updated.encrypted_name.clone_from(&item.name);
                    updated.name_hash = Some(item.hash.clone());
                    // The move signed the key if it wasn't.
                    updated.anonymous_key = false;
                    self.remember(item.link_id.clone(), updated);
                }
                results.push(ItemResult::from(result));
            }
        }
        Ok(results)
    }

    /// Moves items to Proton's trash, where they can be restored. Calls:
    /// ⌈items/100⌉.
    pub async fn trash(&self, ids: &[LinkId]) -> Result<Vec<ItemResult>, DriveError> {
        let mut results = Vec::new();
        for chunk in ids.chunks(TRASH_BATCH) {
            let answer = self.api().trash_links(self.volume_id(), chunk).await?;
            results.extend(answer.into_iter().map(ItemResult::from));
        }
        Ok(results)
    }

    /// Restores items from Proton's trash. Calls: ⌈items/100⌉.
    pub async fn restore(&self, ids: &[LinkId]) -> Result<Vec<ItemResult>, DriveError> {
        let mut results = Vec::new();
        for chunk in ids.chunks(TRASH_BATCH) {
            let answer = self.api().restore_links(self.volume_id(), chunk).await?;
            results.extend(answer.into_iter().map(ItemResult::from));
        }
        Ok(results)
    }

    /// Deletes items in the trash for good, by ID: only what the caller names,
    /// never "everything in the trash" as Proton's own call for that does.
    /// What was trashed meanwhile therefore stays. Calls: ⌈items/100⌉.
    pub async fn delete_from_trash(&self, ids: &[LinkId]) -> Result<Vec<ItemResult>, DriveError> {
        let mut results = Vec::new();
        for chunk in ids.chunks(TRASH_BATCH) {
            let answer = self
                .api()
                .delete_trashed_links(self.volume_id(), chunk)
                .await?;
            results.extend(answer.into_iter().map(ItemResult::from));
        }
        self.forget(ids);
        Ok(results)
    }
}

/// Re-encrypts one item's name and passphrase for its new parent, reusing
/// their session keys as the SDK does.
fn move_item(
    job: &MoveJob,
    new_parent_key: &PrivateKey,
    new_parent_hash_key: &[u8],
    signer: &PrivateKey,
) -> Result<MoveItem, DriveError> {
    let keys = &job.keys;
    let session = proton_crypto::name_session_key(&keys.encrypted_name, &job.old_parent_key)?;
    let name = proton_crypto::encrypt_name(&keys.name, new_parent_key, Some(&session), signer)?;
    let (node_passphrase, node_passphrase_signature) = proton_crypto::encrypt_passphrase(
        keys.keys.passphrase.as_bytes(),
        &keys.keys.passphrase_session_key,
        new_parent_key,
        signer,
    )?;
    Ok(MoveItem {
        link_id: job.link_id.clone(),
        name,
        hash: proton_crypto::lookup_hash(&keys.name, new_parent_hash_key),
        original_hash: keys.name_hash.clone().unwrap_or_default(),
        node_passphrase,
        // Only anonymously signed keys get a signature (SDK-JS `moveNode`:
        // "if and only if the signatures are missing").
        node_passphrase_signature: keys.anonymous_key.then_some(node_passphrase_signature),
    })
}
