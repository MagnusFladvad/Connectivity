//! The open drive: the share key, the signing address, and a cache of every
//! decrypted link's keys, so walking the tree never fetches a key twice.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::StreamExt;
use futures_util::stream::{FuturesOrdered, FuturesUnordered};
use proton_api::{
    ActiveRevision, AddressId, ApiClient, ApiError, DETAILS_BATCH, LinkDetails, LinkId, LinkState,
    LinkType, ShareId, SharedWithMe, VolumeId,
};
use proton_auth::{AccountKeys, AddressKeys};
use proton_crypto::{
    AsPublicKeyRef, ContentKey, FileXattr, NodeKeys, PrivateKey, PublicKey, Secret, Verification,
};

use crate::DriveError;
use crate::node::{Node, NodeType, Revision};

/// The address that signs every change: the share's address.
#[derive(Clone, Debug)]
pub(crate) struct SigningAddress {
    /// Address ID (sent with block uploads).
    pub id: AddressId,
    /// Email (sent as `SignatureAddress` / `SignatureEmail`).
    pub email: String,
    /// The address's primary key.
    pub key: PrivateKey,
}

/// Public keys per signer email. The account's own addresses come from the
/// unlocked keys; anyone else's are fetched once and kept for the drive's life.
pub(crate) struct KeyBook {
    account: AccountKeys,
    others: Mutex<HashMap<String, Vec<PublicKey>>>,
}

impl KeyBook {
    fn new(account: AccountKeys) -> Self {
        Self {
            account,
            others: Mutex::new(HashMap::new()),
        }
    }

    /// Fetches the keys of every email that isn't the account's own and isn't
    /// known yet: one call per email. A refusal is remembered as "no keys", so
    /// those signatures show as unverified instead of failing every listing.
    pub(crate) async fn resolve<'a>(
        &self,
        api: &ApiClient,
        emails: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), DriveError> {
        let mut unknown: Vec<String> = Vec::new();
        {
            let others = lock(&self.others);
            for email in emails.into_iter().filter(|e| !e.is_empty()) {
                let email = email.to_ascii_lowercase();
                if self.account.own_public_keys(&email).is_none()
                    && !others.contains_key(&email)
                    && !unknown.contains(&email)
                {
                    unknown.push(email);
                }
            }
        }
        for email in unknown {
            let keys = match api.public_keys(&email).await {
                Ok(keys) => keys
                    .iter()
                    .filter_map(
                        |key| match proton_crypto::import_public_key(&key.public_key) {
                            Ok(key) => Some(key),
                            Err(error) => {
                                tracing::warn!(%error, "skipping an unreadable public key");
                                None
                            }
                        },
                    )
                    .collect(),
                Err(error @ ApiError::Api { .. }) => {
                    tracing::warn!(%error, "can't get a signer's public keys");
                    Vec::new()
                }
                Err(error) => return Err(error.into()),
            };
            lock(&self.others).insert(email, keys);
        }
        Ok(())
    }

    /// The account's own address with this email.
    pub(crate) fn own_address(&self, email: &str) -> Option<&AddressKeys> {
        self.account
            .addresses
            .iter()
            .find(|address| address.email.eq_ignore_ascii_case(email))
    }

    /// The keys that check a signature by `email`. Without an email the item
    /// was made anonymously and is signed by `fallback` (the SDK's rule).
    pub(crate) fn keys(&self, email: Option<&str>, fallback: &PrivateKey) -> Vec<PublicKey> {
        let Some(email) = email.filter(|e| !e.is_empty()) else {
            return vec![fallback.as_public_key().clone()];
        };
        if let Some(own) = self.account.own_public_keys(email) {
            return own;
        }
        lock(&self.others)
            .get(&email.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }
}

/// Everything needed to change a link later, cached per link.
#[derive(Clone, Debug)]
pub(crate) struct LinkKeys {
    /// Parent folder; `None` for the root.
    pub parent: Option<LinkId>,
    /// File or folder.
    pub node_type: NodeType,
    /// Plain name (re-hashed on move).
    pub name: String,
    /// Encrypted name; its session key is reused on rename and move.
    pub encrypted_name: String,
    /// Name hash, sent as `OriginalHash`.
    pub name_hash: Option<String>,
    /// Node key, passphrase and passphrase session key.
    pub keys: NodeKeys,
    /// The node key was signed anonymously (no `SignatureEmail`): a move must
    /// add a passphrase signature then, and only then.
    pub anonymous_key: bool,
    /// Folders: the key for child name hashes.
    pub hash_key: Option<Secret>,
    /// Files: the content key.
    pub content_key: Option<ContentKey>,
    /// Files: the content key packet (base64); small uploads derive their
    /// verification code from it.
    pub content_key_packet: Option<String>,
}

impl LinkKeys {
    /// The hash key of a folder, for naming its children.
    pub(crate) fn folder_hash_key(&self, id: &LinkId) -> Result<&Secret, DriveError> {
        if self.node_type != NodeType::Folder {
            return Err(DriveError::NotAFolder);
        }
        self.hash_key
            .as_ref()
            .ok_or_else(|| DriveError::KeysNotLoaded(id.clone()))
    }

    /// The content key and its packet, for a file.
    pub(crate) fn file_content(&self) -> Result<(&ContentKey, &str), DriveError> {
        match (&self.content_key, &self.content_key_packet) {
            (Some(key), Some(packet)) if self.node_type == NodeType::File => Ok((key, packet)),
            _ => Err(DriveError::NotAFile),
        }
    }
}

/// Where link details already known (stored by the caller) can be found, so
/// keys are re-derived locally instead of fetched again.
pub trait DetailsSource: Send + Sync {
    /// The stored details of a link, if there are any.
    fn details(&self, id: &LinkId) -> Option<LinkDetails>;
}

/// Decrypted nodes, and the ones that couldn't be.
#[derive(Debug, Default)]
pub struct Listing {
    /// Nodes that decrypted, in the order asked for.
    pub nodes: Vec<Node>,
    /// What Proton sent for each of `nodes` (same order), for storing.
    pub details: Vec<LinkDetails>,
    /// Nodes Proton returned that can't be decrypted, with why.
    pub undecryptable: Vec<(LinkId, DriveError)>,
    /// Links Proton left out of its answer: they don't exist (any more).
    pub missing: Vec<LinkId>,
    /// The folders above `nodes` that had to be fetched to decrypt them and
    /// were not asked for: what a trashed item's place is made of when its
    /// folder isn't known (never the drive's root). Only those not already
    /// known to this process; free, as they were fetched anyway.
    pub ancestors: Vec<(Node, LinkDetails)>,
}

impl Listing {
    /// The listing without unfinished uploads. Nodes and details stay paired.
    fn without_drafts(mut self) -> Self {
        (self.nodes, self.details) = self
            .nodes
            .into_iter()
            .zip(self.details)
            .filter(|(node, _)| node.state != LinkState::Draft)
            .unzip();
        self
    }
}

/// The user's "My files" drive, opened and ready for operations.
pub struct Drive {
    api: Arc<ApiClient>,
    volume: VolumeId,
    share_id: ShareId,
    share_key: PrivateKey,
    signer: SigningAddress,
    book: Arc<KeyBook>,
    root: Node,
    client_uid: String,
    // A std mutex: it's never held across an await.
    links: Arc<Mutex<KeyCache>>,
    /// Keys of the shares other trees hang from (computers), by their root.
    other_roots: Arc<Mutex<HashMap<LinkId, PrivateKey>>>,
    source: Option<Arc<dyn DetailsSource>>,
    /// It is an item in someone else's drive.
    shared_with_me: bool,
}

impl Drive {
    /// Opens "My files" with one call: the volume, the share key and the root
    /// folder. `client_uid` identifies this install, so drafts it leaves behind
    /// can be recognised and removed later.
    pub async fn open(
        api: Arc<ApiClient>,
        account: &AccountKeys,
        client_uid: impl Into<String>,
    ) -> Result<Self, DriveError> {
        let my_files = api.my_files().await.map_err(DriveError::from_opening)?;
        let share = &my_files.share;
        let address = account
            .address(&share.address_id)
            .ok_or(DriveError::NoSigningKey)?;
        let signer = SigningAddress {
            id: address.id.clone(),
            email: address.email.clone(),
            key: address.primary().clone(),
        };
        let book = Arc::new(KeyBook::new(account.clone()));
        let mut emails = vec![share.creator_email.as_str()];
        emails.extend(signer_emails(&my_files.link));
        book.resolve(&api, emails).await?;

        let share_key = proton_crypto::decrypt_node_key(
            &share.key,
            &share.passphrase,
            Some(&share.passphrase_signature),
            &address.keys,
            &book.keys(Some(&share.creator_email), address.primary()),
        )?;
        if !share_key.verification.is_valid() {
            tracing::warn!(verification = ?share_key.verification, "the share key's signature doesn't check out");
        }
        let share_key = share_key.value.key;
        let (root, root_keys) = decrypt_link(&my_files.link, &share_key, &book)?;
        let mut links = KeyCache::default();
        links.insert(root.link_id.clone(), Arc::new(root_keys));
        Ok(Self {
            volume: my_files.volume_id().clone(),
            share_id: share.share_id.clone(),
            api,
            share_key,
            signer,
            book,
            root,
            client_uid: client_uid.into(),
            links: Arc::new(Mutex::new(links)),
            other_roots: Arc::default(),
            source: None,
            shared_with_me: false,
        })
    }

    /// Opens an item someone shares with this account, with its own keys and
    /// signer. Calls: 2, plus one per signer not met before.
    pub async fn open_shared(&self, item: &SharedWithMe) -> Result<Self, DriveError> {
        let share = self.api.share(&item.share_id).await?;
        let (signer, share_key) = self.unlock_share(&share).await?;
        let not_found = || DriveError::NotFound(item.link_id.clone());
        let mut details = self
            .api
            .link_details(&item.volume_id, std::slice::from_ref(&item.link_id))
            .await?
            .into_iter()
            .next()
            .ok_or_else(not_found)?;
        details.link.parent_link_id = None;
        self.book
            .resolve(&self.api, signer_emails(&details))
            .await?;
        let (root, root_keys) = decrypt_link(&details, &share_key, &self.book)?;
        let mut links = KeyCache::default();
        links.insert(root.link_id.clone(), Arc::new(root_keys));
        Ok(Self {
            api: Arc::clone(&self.api),
            volume: item.volume_id.clone(),
            share_id: item.share_id.clone(),
            share_key,
            signer,
            book: Arc::clone(&self.book),
            root,
            client_uid: self.client_uid.clone(),
            links: Arc::new(Mutex::new(links)),
            other_roots: Arc::default(),
            source: None,
            shared_with_me: true,
        })
    }

    /// Looks up uncached keys in `source` before asking Proton.
    #[must_use]
    pub fn with_details_source(mut self, source: Arc<dyn DetailsSource>) -> Self {
        self.source = Some(source);
        self
    }

    /// The root folder of "My files".
    #[must_use]
    pub fn root(&self) -> &Node {
        &self.root
    }

    /// Whether this is an item someone shares with this account, not its own
    /// drive.
    #[must_use]
    pub fn is_shared_with_me(&self) -> bool {
        self.shared_with_me
    }

    /// The drive's volume.
    #[must_use]
    pub fn volume_id(&self) -> &VolumeId {
        &self.volume
    }

    /// The "My files" share.
    #[must_use]
    pub fn share_id(&self) -> &ShareId {
        &self.share_id
    }

    /// The API client the drive uses.
    #[must_use]
    pub fn api(&self) -> &Arc<ApiClient> {
        &self.api
    }

    /// This install's ID, as sent with drafts.
    #[must_use]
    pub fn client_uid(&self) -> &str {
        &self.client_uid
    }

    /// Unlocks a share and remembers its key for the folder it opens.
    pub(crate) async fn open_share(&self, share: &proton_api::Share) -> Result<(), DriveError> {
        let (_, key) = self.unlock_share(share).await?;
        lock(&self.other_roots).insert(share.link_id.clone(), key);
        Ok(())
    }

    /// A share's key and the address it is open to.
    async fn unlock_share(
        &self,
        share: &proton_api::Share,
    ) -> Result<(SigningAddress, PrivateKey), DriveError> {
        let address = share
            .address_id
            .as_ref()
            .and_then(|id| self.book.account.address(id))
            .ok_or(DriveError::NoSigningKey)?
            .clone();
        self.book
            .resolve(&self.api, [share.creator_email.as_str()])
            .await?;
        let signers = self
            .book
            .keys(Some(&share.creator_email), address.primary());
        let signer = SigningAddress {
            id: address.id.clone(),
            email: address.email.clone(),
            key: address.primary().clone(),
        };
        let share = share.clone();
        let key = blocking(move || {
            let key = proton_crypto::decrypt_node_key(
                &share.key,
                &share.passphrase,
                Some(&share.passphrase_signature),
                &address.keys,
                &signers,
            )?;
            if !key.verification.is_valid() {
                tracing::warn!(share = %share.share_id, "a share key's signature doesn't check out");
            }
            Ok(key.value.key)
        })
        .await?;
        Ok((signer, key))
    }

    /// Whether the share that opens this folder is unlocked already.
    pub(crate) fn knows_root(&self, root: &LinkId) -> bool {
        lock(&self.other_roots).contains_key(root)
    }

    /// The key a root folder's own name and passphrase are encrypted to.
    pub(crate) fn root_parent_key(&self, root: &LinkId) -> PrivateKey {
        lock(&self.other_roots)
            .get(root)
            .unwrap_or(&self.share_key)
            .clone()
    }

    pub(crate) fn signer(&self) -> &SigningAddress {
        &self.signer
    }

    pub(crate) fn book(&self) -> &Arc<KeyBook> {
        &self.book
    }

    /// Fetches and decrypts links, by ID. Their ancestors are fetched too if
    /// their keys aren't cached yet (level by level, batched), and cached but
    /// not returned. Calls: ⌈ids/100⌉ details calls, plus one per uncached
    /// ancestor level.
    ///
    /// # Panics
    ///
    /// Never: every link that decrypted was fetched first.
    pub async fn load_nodes(&self, ids: &[LinkId]) -> Result<Listing, DriveError> {
        let mut seen = HashSet::new();
        let requested: Vec<LinkId> = ids
            .iter()
            .filter(|id| seen.insert((*id).clone()))
            .cloned()
            .collect();
        let mut fetched = self.fetch_details(&requested).await?;

        let mut absent = HashSet::new();
        loop {
            let missing: Vec<LinkId> = {
                let links = lock(&self.links);
                let mut seen = HashSet::new();
                fetched
                    .values()
                    .filter_map(|details| details.link.parent_link_id.as_ref())
                    .filter(|parent| {
                        !fetched.contains_key(*parent)
                            && !links.contains_key(parent)
                            && !absent.contains(*parent)
                    })
                    .filter(|parent| seen.insert((*parent).clone()))
                    .cloned()
                    .collect()
            };
            if missing.is_empty() {
                break;
            }
            let found = self.fetch_details(&missing).await?;
            absent.extend(missing.into_iter().filter(|id| !found.contains_key(id)));
            fetched.extend(found);
        }

        self.book
            .resolve(&self.api, fetched.values().flat_map(signer_emails))
            .await?;
        let mut raw: HashMap<LinkId, LinkDetails> = requested
            .iter()
            .filter_map(|id| Some((id.clone(), fetched.get(id)?.clone())))
            .collect();
        let asked: HashSet<&LinkId> = requested.iter().collect();
        let above: HashMap<LinkId, LinkDetails> = fetched
            .iter()
            .filter(|(id, details)| !asked.contains(*id) && details.link.parent_link_id.is_some())
            .map(|(id, details)| (id.clone(), details.clone()))
            .collect();
        let mut decrypted = self.decrypt_all(fetched).await;

        let mut listing = Listing::default();
        for id in requested {
            match decrypted.remove(&id) {
                Some(Ok(node)) => {
                    listing
                        .details
                        .push(raw.remove(&id).expect("decrypted links were fetched"));
                    listing.nodes.push(node);
                }
                Some(Err(error)) => listing.undecryptable.push((id, error)),
                None => listing.missing.push(id),
            }
        }
        // What was fetched above them, decrypted along the way.
        for (id, details) in above {
            if let Some(Ok(node)) = decrypted.remove(&id) {
                listing.ancestors.push((node, details));
            }
        }
        Ok(listing)
    }

    /// Decrypts details that were stored earlier. Calls: none, except one per
    /// signer not met before. What hangs from a link that isn't among them, or
    /// known already, comes back as undecryptable.
    pub async fn read_details(&self, stored: Vec<LinkDetails>) -> Result<Listing, DriveError> {
        self.book
            .resolve(&self.api, stored.iter().flat_map(signer_emails))
            .await?;
        let stored: HashMap<LinkId, LinkDetails> = stored
            .into_iter()
            .map(|details| (details.link.link_id.clone(), details))
            .collect();
        let mut listing = Listing::default();
        let mut raw = stored.clone();
        for (id, result) in self.decrypt_all(stored).await {
            match (result, raw.remove(&id)) {
                (Ok(node), Some(details)) => {
                    listing.nodes.push(node);
                    listing.details.push(details);
                }
                (Ok(_), None) => {}
                (Err(error), _) => listing.undecryptable.push((id, error)),
            }
        }
        Ok(listing)
    }

    /// Lists a folder's children (drafts left out). Calls: one per page of
    /// children, then ⌈children/100⌉ details calls.
    pub async fn list_folder(&self, folder: &LinkId) -> Result<Listing, DriveError> {
        let ids = self.child_ids(folder).await?;
        Ok(self.load_nodes(&ids).await?.without_drafts())
    }

    /// A folder's children except those `known` (drafts left out): only the
    /// others' details are fetched, for a folder whose known children events
    /// keep current. Calls: one per page of children, then ⌈the others/100⌉
    /// details calls.
    pub async fn list_new_children(
        &self,
        folder: &LinkId,
        known: &(dyn Fn(&LinkId) -> bool + Sync),
    ) -> Result<Listing, DriveError> {
        let ids: Vec<LinkId> = self
            .child_ids(folder)
            .await?
            .into_iter()
            .filter(|id| !known(id))
            .collect();
        Ok(self.load_nodes(&ids).await?.without_drafts())
    }

    /// The IDs of a folder's children (drafts included, they're told apart
    /// once the details are in): one call per page.
    async fn child_ids(&self, folder: &LinkId) -> Result<Vec<LinkId>, DriveError> {
        if self.link_keys(folder).await?.node_type != NodeType::Folder {
            return Err(DriveError::NotAFolder);
        }
        let mut ids = Vec::new();
        let mut anchor = None;
        loop {
            let page = self
                .api
                .children(&self.volume, folder, anchor.as_ref())
                .await?;
            ids.extend(page.link_ids);
            match page.anchor_id {
                Some(next) if page.more => anchor = Some(next),
                _ => break,
            }
        }
        Ok(ids)
    }

    /// Lists several folders at once (drafts left out): the children's IDs
    /// [`LISTING_CALLS_AT_ONCE`] folders at a time, then one run of details
    /// calls for all of them, as many at once,
    /// so many small folders cost ⌈all children/100⌉ details calls and not
    /// one or more each. Calls: one per page of children, then
    /// ⌈children of all/100⌉ details calls.
    pub async fn list_folders(
        &self,
        folders: &[LinkId],
    ) -> Result<Vec<(LinkId, Listing)>, DriveError> {
        // In the folders' order, a few calls in flight.
        let mut children: Vec<(LinkId, Vec<LinkId>)> = Vec::with_capacity(folders.len());
        let mut waiting = folders.iter();
        let mut running = FuturesOrdered::new();
        loop {
            while running.len() < LISTING_CALLS_AT_ONCE
                && let Some(folder) = waiting.next()
            {
                running.push_back(async move { (folder.clone(), self.child_ids(folder).await) });
            }
            let Some((folder, ids)) = running.next().await else {
                break;
            };
            children.push((folder, ids?));
        }
        let all: Vec<LinkId> = children
            .iter()
            .flat_map(|(_, ids)| ids.iter().cloned())
            .collect();
        let loaded = self.load_nodes(&all).await?.without_drafts();
        let mut nodes: HashMap<LinkId, (Node, LinkDetails)> = loaded
            .nodes
            .into_iter()
            .zip(loaded.details)
            .map(|(node, details)| (node.link_id.clone(), (node, details)))
            .collect();
        let mut undecryptable: HashMap<LinkId, DriveError> =
            loaded.undecryptable.into_iter().collect();
        let missing: HashSet<LinkId> = loaded.missing.into_iter().collect();
        Ok(children
            .into_iter()
            .map(|(folder, ids)| {
                let mut listing = Listing::default();
                for id in ids {
                    if let Some((node, details)) = nodes.remove(&id) {
                        listing.nodes.push(node);
                        listing.details.push(details);
                    } else if let Some(error) = undecryptable.remove(&id) {
                        listing.undecryptable.push((id, error));
                    } else if missing.contains(&id) {
                        listing.missing.push(id);
                    }
                }
                (folder, listing)
            })
            .collect())
    }

    /// Everything in Proton's trash.
    pub async fn trashed(&self) -> Result<Listing, DriveError> {
        let ids = self.api.trashed_links(&self.volume).await?;
        self.load_nodes(&ids).await
    }

    /// Drops cached keys, e.g. of links an event says were deleted.
    pub fn forget(&self, ids: &[LinkId]) {
        let mut links = lock(&self.links);
        for id in ids {
            links.remove(id);
        }
    }

    /// A link's keys: from the cache, else loaded (with its ancestors).
    pub(crate) async fn link_keys(&self, id: &LinkId) -> Result<Arc<LinkKeys>, DriveError> {
        if let Some(keys) = self.cached(id) {
            return Ok(keys);
        }
        if self.load_from_source(id).await?
            && let Some(keys) = self.cached(id)
        {
            return Ok(keys);
        }
        let listing = self.load_nodes(std::slice::from_ref(id)).await?;
        if let Some(keys) = self.cached(id) {
            return Ok(keys);
        }
        Err(listing
            .undecryptable
            .into_iter()
            .find(|(link, _)| link == id)
            .map_or_else(|| DriveError::NotFound(id.clone()), |(_, error)| error))
    }

    /// Decrypts a link and its uncached ancestors from the details source,
    /// without API calls (except public keys of other signers). False if the
    /// source doesn't have the whole chain or the link didn't decrypt.
    async fn load_from_source(&self, id: &LinkId) -> Result<bool, DriveError> {
        let Some(source) = &self.source else {
            return Ok(false);
        };
        let mut chain = HashMap::new();
        let mut next = Some(id.clone());
        while let Some(current) = next {
            if self.cached(&current).is_some() {
                break;
            }
            let Some(details) = source.details(&current) else {
                return Ok(false);
            };
            let parent = details.link.parent_link_id.clone();
            chain.insert(current, details);
            next = parent;
        }
        self.book
            .resolve(&self.api, chain.values().flat_map(signer_emails))
            .await?;
        self.decrypt_all(chain).await;
        Ok(self.cached(id).is_some())
    }

    /// Loads the links whose keys aren't cached, in one batch. Returns why
    /// each one that still isn't cached couldn't be loaded.
    pub(crate) async fn load_uncached(
        &self,
        ids: &[LinkId],
    ) -> Result<HashMap<LinkId, DriveError>, DriveError> {
        let uncached: Vec<LinkId> = ids
            .iter()
            .filter(|id| self.cached(id).is_none())
            .cloned()
            .collect();
        if uncached.is_empty() {
            return Ok(HashMap::new());
        }
        let listing = self.load_nodes(&uncached).await?;
        let mut errors: HashMap<LinkId, DriveError> = listing.undecryptable.into_iter().collect();
        for id in listing.missing {
            errors.insert(id.clone(), DriveError::NotFound(id));
        }
        Ok(errors)
    }

    pub(crate) fn cached(&self, id: &LinkId) -> Option<Arc<LinkKeys>> {
        lock(&self.links).get(id).cloned()
    }

    pub(crate) fn remember(&self, id: LinkId, keys: LinkKeys) {
        lock(&self.links).insert(id, Arc::new(keys));
    }

    /// Details for any number of links, in batches of 100, up to
    /// [`LISTING_CALLS_AT_ONCE`] batches in flight.
    async fn fetch_details(
        &self,
        ids: &[LinkId],
    ) -> Result<HashMap<LinkId, LinkDetails>, DriveError> {
        let mut fetched = HashMap::with_capacity(ids.len());
        let mut waiting = ids.chunks(DETAILS_BATCH);
        let mut running = FuturesUnordered::new();
        loop {
            while running.len() < LISTING_CALLS_AT_ONCE
                && let Some(batch) = waiting.next()
            {
                running.push(self.api.link_details(&self.volume, batch));
            }
            let Some(batch) = running.next().await else {
                break;
            };
            for mut details in batch? {
                // What is above a shared item isn't shared, so for this account
                // it hangs from its share.
                if self.root.link_id == details.link.link_id
                    || self.knows_root(&details.link.link_id)
                {
                    details.link.parent_link_id = None;
                }
                fetched.insert(details.link.link_id.clone(), details);
            }
        }
        Ok(fetched)
    }

    /// Decrypts in rounds, each node once its parent's keys are cached, off the
    /// async threads. Nodes whose parent never decrypts get `KeysNotLoaded`.
    async fn decrypt_all(
        &self,
        mut pending: HashMap<LinkId, LinkDetails>,
    ) -> HashMap<LinkId, Result<Node, DriveError>> {
        let links = Arc::clone(&self.links);
        let book = Arc::clone(&self.book);
        let share_key = self.share_key.clone();
        let other_roots = Arc::clone(&self.other_roots);
        let work = move || {
            let mut results = HashMap::new();
            loop {
                let ready: Vec<(LinkId, PrivateKey)> = {
                    let mut links = lock(&links);
                    pending
                        .iter()
                        .filter_map(|(id, details)| {
                            let parent_key = match &details.link.parent_link_id {
                                None => lock(&other_roots).get(id).unwrap_or(&share_key).clone(),
                                Some(parent) => links.get(parent)?.keys.key.clone(),
                            };
                            Some((id.clone(), parent_key))
                        })
                        .collect()
                };
                if ready.is_empty() {
                    break;
                }
                for (id, parent_key) in ready {
                    let details = pending.remove(&id).expect("ready links are pending");
                    let result = decrypt_link(&details, &parent_key, &book).map(|(node, keys)| {
                        lock(&links).insert(id.clone(), Arc::new(keys));
                        node
                    });
                    if let Err(error) = &result {
                        tracing::warn!(link = %id, %error, "can't decrypt a link");
                    }
                    results.insert(id, result);
                }
            }
            for (id, details) in pending {
                let parent = details
                    .link
                    .parent_link_id
                    .expect("links without a parent never wait");
                results.insert(id, Err(DriveError::KeysNotLoaded(parent)));
            }
            results
        };
        joined(tokio::task::spawn_blocking(work).await)
    }
}

/// Runs crypto work on the blocking pool, so it doesn't stall other tasks.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DriveError> + Send + 'static,
) -> Result<T, DriveError> {
    joined(tokio::task::spawn_blocking(work).await)
}

/// The result of a finished task; a panic in it is passed on.
pub(crate) fn joined<T>(result: Result<T, tokio::task::JoinError>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

/// Listing calls (children pages, details batches) one listing keeps in
/// flight. The API client's metadata limit still caps the whole
/// daemon; Proton's macOS app keeps 16 in flight for its first listing.
const LISTING_CALLS_AT_ONCE: usize = 4;

/// How many links' decrypted keys are kept. A key dropped is
/// derived again from the stored details, without an API call.
const KEYS_KEPT: usize = 20_000;

/// Decrypted link keys, the least recently used dropped once there are more
/// than [`KEYS_KEPT`], so a huge drive doesn't keep every key in memory.
pub(crate) struct KeyCache<V = Arc<LinkKeys>> {
    keys: HashMap<LinkId, (V, u64)>,
    clock: u64,
    kept: usize,
}

impl<V> Default for KeyCache<V> {
    fn default() -> Self {
        Self::keeping(KEYS_KEPT)
    }
}

impl<V> KeyCache<V> {
    fn keeping(kept: usize) -> Self {
        Self {
            keys: HashMap::new(),
            clock: 0,
            kept,
        }
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    pub(crate) fn get(&mut self, id: &LinkId) -> Option<&V> {
        let now = self.tick();
        let (keys, used) = self.keys.get_mut(id)?;
        *used = now;
        Some(keys)
    }

    pub(crate) fn contains_key(&self, id: &LinkId) -> bool {
        self.keys.contains_key(id)
    }

    pub(crate) fn remove(&mut self, id: &LinkId) {
        self.keys.remove(id);
    }

    pub(crate) fn insert(&mut self, id: LinkId, keys: V) {
        let now = self.tick();
        self.keys.insert(id, (keys, now));
        if self.keys.len() > self.kept + self.kept / 10 {
            // A tenth at a time: sorting happens once per 2,000 inserts.
            let mut used: Vec<u64> = self.keys.values().map(|(_, used)| *used).collect();
            used.sort_unstable();
            let cut = used[self.keys.len() - self.kept];
            self.keys.retain(|_, (_, used)| *used >= cut);
        }
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every email whose keys checking this link's signatures needs.
fn signer_emails(details: &LinkDetails) -> impl Iterator<Item = &str> {
    let revision = details
        .file
        .as_ref()
        .and_then(|file| file.active_revision.as_ref())
        .and_then(|revision| revision.signature_email.as_deref());
    [
        details.link.signature_email.as_deref(),
        details.link.name_signature_email.as_deref(),
        revision,
    ]
    .into_iter()
    .flatten()
}

/// The first failed check of two (both valid → valid).
fn first_failure(first: Verification, second: Verification) -> Verification {
    if first.is_valid() { second } else { first }
}

/// Decrypts a link with its parent's key (the share key for the root); which
/// signer checks what is in docs/apis/proton.md The book must already know every
/// signer email (`KeyBook::resolve`).
pub(crate) fn decrypt_link(
    details: &LinkDetails,
    parent_key: &PrivateKey,
    book: &KeyBook,
) -> Result<(Node, LinkKeys), DriveError> {
    let link = &details.link;
    let node_type = match link.link_type {
        LinkType::Folder => NodeType::Folder,
        LinkType::File => NodeType::File,
        LinkType::Album | LinkType::Other(_) => return Err(DriveError::Unsupported),
    };
    // Anonymous items are signed with the parent key.
    let key_signers = book.keys(link.signature_email.as_deref(), parent_key);
    let name_signers = book.keys(link.name_signature_email.as_deref(), parent_key);
    let name = proton_crypto::decrypt_name(&link.name, parent_key, &name_signers)?;
    let passphrase_signature =
        Some(link.node_passphrase_signature.as_str()).filter(|s| !s.is_empty());
    let keys = proton_crypto::decrypt_node_key(
        &link.node_key,
        &link.node_passphrase,
        passphrase_signature,
        std::slice::from_ref(parent_key),
        &key_signers,
    )?;
    let mut key_verified = keys.verification;
    let keys = keys.value;

    let mut hash_key = None;
    let mut content_key = None;
    let mut content_key_packet = None;
    let mut mime_type = None;
    let mut revision = None;
    match node_type {
        NodeType::Folder => {
            let armored = details
                .folder
                .as_ref()
                .and_then(|folder| folder.node_hash_key.as_deref());
            if let Some(armored) = armored {
                let decrypted = proton_crypto::decrypt_hash_key(armored, &keys.key, &key_signers)?;
                key_verified = first_failure(key_verified, decrypted.verification);
                hash_key = Some(decrypted.value);
            }
        }
        NodeType::File => {
            let file = details.file.as_ref().ok_or_else(|| {
                ApiError::Decode(format!(
                    "file {} came without its file details",
                    link.link_id
                ))
            })?;
            let signature = file
                .content_key_packet_signature
                .as_deref()
                .filter(|s| !s.is_empty());
            let decrypted = proton_crypto::decrypt_content_key(
                &file.content_key_packet,
                signature,
                &keys.key,
                &key_signers,
            )?;
            key_verified = first_failure(key_verified, decrypted.verification);
            content_key = Some(decrypted.value);
            content_key_packet = Some(file.content_key_packet.clone());
            mime_type.clone_from(&file.media_type);
            revision = file
                .active_revision
                .as_ref()
                .map(|active| decrypt_revision(active, &keys.key, book));
        }
    }

    let node = Node {
        link_id: link.link_id.clone(),
        parent_id: link.parent_link_id.clone(),
        node_type,
        state: link.state,
        name: name.value.clone(),
        name_verified: name.verification,
        key_verified,
        name_hash: link.name_hash.clone(),
        mime_type,
        create_time: link.create_time,
        modify_time: link.modify_time,
        trash_time: link.trash_time,
        revision,
        shared: details.sharing.is_some(),
    };
    let keys = LinkKeys {
        parent: link.parent_link_id.clone(),
        node_type,
        name: name.value,
        encrypted_name: link.name.clone(),
        name_hash: link.name_hash.clone(),
        keys,
        anonymous_key: link.signature_email.as_deref().is_none_or(str::is_empty),
        hash_key,
        content_key,
        content_key_packet,
    };
    Ok((node, keys))
}

/// A file's current version from its extended attributes. Attributes that
/// don't decrypt leave the fields empty and are flagged, not refused.
pub(crate) fn decrypt_revision(
    active: &ActiveRevision,
    node_key: &PrivateKey,
    book: &KeyBook,
) -> Revision {
    // Anonymous revisions are signed with the node key.
    let signers = book.keys(active.signature_email.as_deref(), node_key);
    let (xattr, attributes_verified) = match active.xattr.as_deref() {
        None => (FileXattr::default(), Verification::NotSigned),
        Some(armored) => {
            let decrypted =
                proton_crypto::decrypt_xattr(armored, node_key, &signers).and_then(|decrypted| {
                    Ok((
                        FileXattr::from_json(&decrypted.value)?,
                        decrypted.verification,
                    ))
                });
            decrypted.unwrap_or_else(|error| {
                tracing::warn!(revision = %active.revision_id, %error, "can't read a revision's attributes");
                (FileXattr::default(), Verification::Invalid(error.to_string()))
            })
        }
    };
    let modification_time = xattr.modification_time();
    let common = xattr.common;
    Revision {
        id: active.revision_id.clone(),
        size: common.size,
        modification_time,
        sha1: common.digests.and_then(|digests| digests.sha1),
        block_sizes: common.block_sizes,
        encrypted_size: active.encrypted_size,
        signature_email: active.signature_email.clone(),
        attributes_verified,
        thumbnails: active.thumbnails.clone(),
    }
}

#[cfg(test)]
mod tests {
    use proton_api::LinkId;

    use super::KeyCache;

    #[test]
    fn the_least_recently_used_keys_go_first() {
        let mut cache: KeyCache<u32> = KeyCache::keeping(100);
        for number in 0..100 {
            cache.insert(LinkId::new(format!("link-{number}")), number);
        }
        // The oldest is used again, so it is no longer the oldest.
        assert_eq!(cache.get(&LinkId::new("link-0")), Some(&0));
        for number in 100..111 {
            cache.insert(LinkId::new(format!("link-{number}")), number);
        }
        assert!(cache.keys.len() <= 100, "{}", cache.keys.len());
        assert!(cache.contains_key(&LinkId::new("link-0")), "it was used");
        assert!(cache.contains_key(&LinkId::new("link-110")), "it is newest");
        assert!(
            !cache.contains_key(&LinkId::new("link-1")),
            "it was not used"
        );
    }
}
