//! What the fake server knows: one account, one drive, sessions and events.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde_json::{Value, json};

use crate::faults::Fault;
use crate::request::Recorded;
use crate::routes_sharing::{Received, Shared};

/// The fake account. Keys are opaque JSON, as the API returns them.
#[derive(Clone, Debug)]
pub struct Account {
    /// Login name.
    pub username: String,
    /// `User` object for `GET core/v4/users` (with `Keys`).
    pub user: Value,
    /// `Addresses` array.
    pub addresses: Value,
    /// Public keys per email for `GET core/v4/keys/all`.
    pub public_keys: HashMap<String, Value>,
    /// The My files share (`Share` object of `GET drive/v2/shares/my-files`).
    pub share: Value,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            username: "tester@proton.me".to_owned(),
            user: json!({ "ID": "user-1", "Name": "tester", "Keys": [] }),
            addresses: json!([]),
            public_keys: HashMap::new(),
            share: json!({
                "ShareID": "share-1",
                "CreatorEmail": "tester@proton.me",
                "Key": "share-key",
                "Passphrase": "share-passphrase",
                "PassphraseSignature": "share-passphrase-signature",
                "AddressID": "address-1",
            }),
        }
    }
}

/// A link to put in the drive, as a test fixture.
#[derive(Clone, Debug)]
pub struct LinkSeed {
    /// Link ID.
    pub id: String,
    /// Parent folder; `None` for the root.
    pub parent: Option<String>,
    /// Folder or file.
    pub is_folder: bool,
    /// Encrypted name (opaque).
    pub name: String,
    /// Name hash.
    pub hash: String,
}

/// Key material for the root folder.
#[derive(Clone, Debug)]
pub struct RootSeed {
    /// Encrypted name (to the share key).
    pub name: String,
    /// Armored node key.
    pub node_key: String,
    /// Node passphrase, encrypted to the share key.
    pub node_passphrase: String,
    /// Signature over the passphrase.
    pub node_passphrase_signature: String,
    /// Hash key, encrypted to the node key.
    pub node_hash_key: String,
    /// The address that signed it all.
    pub signature_email: String,
}

/// A folder another account shares with this one.
#[derive(Clone, Debug)]
pub struct ReceivedSeed {
    /// The share: `Key`, `Passphrase`, … as this account gets it.
    pub share: Value,
    /// The folder.
    pub root: RootSeed,
    /// What this account may do: 4 view, 6 edit, 22 also share.
    pub permissions: u8,
    /// The invitation (`InviterEmail`, `KeyPacket`, …) if it isn't answered.
    pub invitation: Option<Value>,
}

/// A computer that syncs to the drive.
#[derive(Clone, Debug)]
pub(crate) struct Computer {
    /// Its entry in `GET drive/devices`.
    pub device: Value,
    /// Its share as `GET drive/shares/{id}` returns it.
    pub share: Value,
}

/// A stored block.
#[derive(Clone, Debug, Default)]
pub(crate) struct Block {
    pub data: Option<Vec<u8>>,
    /// Base64 SHA-256 of the data as uploaded (kept if the data is corrupted).
    pub hash: String,
    pub enc_signature: String,
    /// Token the client must send for this block (verification).
    pub expected_verifier: Vec<u8>,
    pub download_token: String,
}

/// A revision of a file.
#[derive(Clone, Debug, Default)]
pub(crate) struct Revision {
    pub id: String,
    /// 0 draft, 1 active, 2 obsolete.
    pub state: u8,
    pub create_time: i64,
    pub verification_code: Vec<u8>,
    pub blocks: BTreeMap<u32, Block>,
    pub manifest_signature: Option<String>,
    pub xattr: Option<String>,
    pub signature_email: Option<String>,
    pub client_uid: Option<String>,
    /// Thumbnails as (ID, base64 hash), in manifest order.
    pub thumbnails: Vec<(String, String)>,
}

impl Revision {
    /// `Thumbnails` as the revision and details calls return them.
    pub fn thumbnails_json(&self) -> Value {
        self.thumbnails
            .iter()
            .map(|(id, hash)| json!({ "ThumbnailID": id, "Type": 1, "Hash": hash, "Size": 0 }))
            .collect()
    }
}

/// A file or folder.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub id: String,
    pub parent: Option<String>,
    pub is_folder: bool,
    /// 0 draft, 1 active, 2 trashed.
    pub state: u8,
    pub create_time: i64,
    pub modify_time: i64,
    pub trash_time: Option<i64>,
    pub name: String,
    pub hash: String,
    pub node_key: String,
    pub node_passphrase: String,
    pub node_passphrase_signature: String,
    pub signature_email: Option<String>,
    pub name_signature_email: Option<String>,
    pub node_hash_key: Option<String>,
    pub folder_xattr: Option<String>,
    pub mime_type: Option<String>,
    pub content_key_packet: Option<String>,
    pub content_key_packet_signature: Option<String>,
    pub revisions: Vec<Revision>,
}

impl Link {
    pub fn new(id: String, parent: Option<String>, is_folder: bool, now: i64) -> Self {
        Self {
            id,
            parent,
            is_folder,
            state: 1,
            create_time: now,
            modify_time: now,
            trash_time: None,
            name: String::new(),
            hash: String::new(),
            node_key: "node-key".to_owned(),
            node_passphrase: "node-passphrase".to_owned(),
            node_passphrase_signature: "node-passphrase-signature".to_owned(),
            signature_email: None,
            name_signature_email: None,
            node_hash_key: is_folder.then(|| "node-hash-key".to_owned()),
            folder_xattr: None,
            mime_type: None,
            content_key_packet: None,
            content_key_packet_signature: None,
            revisions: Vec::new(),
        }
    }

    pub fn active_revision(&self) -> Option<&Revision> {
        self.revisions.iter().find(|r| r.state == 1)
    }

    /// The link as `POST drive/v2/volumes/{vol}/links` returns it.
    pub fn details(&self) -> Value {
        let link = json!({
            "LinkID": self.id,
            "Type": if self.is_folder { 1 } else { 2 },
            "ParentLinkID": self.parent,
            "State": self.state,
            "CreateTime": self.create_time,
            "ModifyTime": self.modify_time,
            "TrashTime": self.trash_time,
            "Name": self.name,
            "NameHash": Some(&self.hash).filter(|hash| !hash.is_empty()),
            "NodeKey": self.node_key,
            "NodePassphrase": self.node_passphrase,
            "NodePassphraseSignature": self.node_passphrase_signature,
            "SignatureEmail": self.signature_email,
            "NameSignatureEmail": self.name_signature_email,
            "OwnedBy": { "Email": null, "Organization": null },
            "DirectPermissions": null,
            "ThirdParty": false,
            "Sdk": false,
        });
        if self.is_folder {
            json!({
                "Link": link,
                "Folder": {
                    "NodeHashKey": self.node_hash_key,
                    "XAttr": self.folder_xattr,
                    "IsImported": false,
                },
                "File": null, "Album": null, "Sharing": null, "Membership": null,
            })
        } else {
            let active = self.active_revision().map(|r| {
                json!({
                    "RevisionID": r.id,
                    "CreateTime": r.create_time,
                    "EncryptedSize": r.blocks.values()
                        .map(|b| b.data.as_ref().map_or(0, Vec::len)).sum::<usize>(),
                    "ChecksumVerified": true,
                    "ManifestSignature": r.manifest_signature,
                    "XAttr": r.xattr,
                    "Thumbnails": r.thumbnails_json(),
                    "SignatureEmail": r.signature_email,
                    "IsImported": false, "ThirdParty": false, "Sdk": false,
                })
            });
            let total: usize = self
                .revisions
                .iter()
                .flat_map(|r| r.blocks.values())
                .map(|b| b.data.as_ref().map_or(0, Vec::len))
                .sum();
            json!({
                "Link": link,
                "File": {
                    "ActiveRevision": active,
                    "TotalEncryptedSize": total,
                    "ContentKeyPacket": self.content_key_packet,
                    "ContentKeyPacketSignature": self.content_key_packet_signature,
                    "MediaType": self.mime_type,
                },
                "Folder": null, "Album": null, "Sharing": null, "Membership": null,
            })
        }
    }
}

/// A session the fake handed out.
#[derive(Clone, Debug)]
pub(crate) struct Session {
    pub access_token: String,
    pub refresh_token: String,
}

/// A stored volume event.
#[derive(Clone, Debug)]
pub(crate) struct Event {
    pub id: String,
    pub kind: u8,
    pub link_id: String,
    pub parent: Option<String>,
    pub trashed: bool,
    pub volume: String,
}

/// Everything the fake holds. Locked as a whole per request.
pub(crate) struct State {
    pub base_url: String,
    pub account: Account,
    pub sessions: HashMap<String, Session>,
    /// Browser sign-ins by selector: (user code, the session once approved).
    pub forks: HashMap<String, (String, Option<Value>)>,
    pub volume_id: String,
    pub root_id: String,
    pub used_space: u64,
    pub max_space: u64,
    pub links: BTreeMap<String, Link>,
    pub computers: Vec<Computer>,
    /// What this account shares.
    pub shares: Vec<Shared>,
    /// What others share with it.
    pub received: Vec<Received>,
    /// Public links it saved.
    pub bookmarks: Vec<Value>,
    /// Thumbnails by ID.
    pub thumbnails: HashMap<String, Vec<u8>>,
    pub events: Vec<Event>,
    /// Storage token → (link, revision, block index).
    pub storage: HashMap<String, (String, String, u32)>,
    pub children_page_size: usize,
    pub requests: Vec<Recorded>,
    pub faults: VecDeque<Fault>,
    pub counter: u64,
    pub now: i64,
}

impl State {
    pub fn new(account: Account, base_url: String) -> Self {
        let now = 1_760_000_000;
        let mut state = Self {
            base_url,
            account,
            sessions: HashMap::new(),
            forks: HashMap::new(),
            volume_id: "volume-1".to_owned(),
            root_id: "root".to_owned(),
            used_space: 0,
            max_space: 500 * 1024 * 1024 * 1024,
            links: BTreeMap::new(),
            computers: Vec::new(),
            shares: Vec::new(),
            received: Vec::new(),
            bookmarks: Vec::new(),
            thumbnails: HashMap::new(),
            events: Vec::new(),
            storage: HashMap::new(),
            children_page_size: 150,
            requests: Vec::new(),
            faults: VecDeque::new(),
            counter: 0,
            now,
        };
        let mut root = Link::new("root".to_owned(), None, true, now);
        root.name = "root-name".to_owned();
        state.links.insert(root.id.clone(), root);
        state
    }

    /// Adds a folder with real keys that hangs from a share.
    pub fn insert_root(&mut self, id: &str, root: RootSeed) {
        let mut link = Link::new(id.to_owned(), None, true, self.now);
        link.name = root.name;
        link.node_key = root.node_key;
        link.node_passphrase = root.node_passphrase;
        link.node_passphrase_signature = root.node_passphrase_signature;
        link.node_hash_key = Some(root.node_hash_key);
        link.signature_email = Some(root.signature_email.clone());
        link.name_signature_email = Some(root.signature_email);
        self.links.insert(link.id.clone(), link);
    }

    /// A fresh unique ID with a prefix.
    pub fn next_id(&mut self, prefix: &str) -> String {
        self.counter += 1;
        format!("{prefix}-{}", self.counter)
    }

    /// Records a volume event.
    pub fn push_event(&mut self, event_type: u8, link_id: &str) {
        let (parent, trashed) = self
            .links
            .get(link_id)
            .map_or((None, false), |l| (l.parent.clone(), l.state == 2));
        let id = format!("event-{}", self.events.len() + 1);
        self.events.push(Event {
            id,
            kind: event_type,
            link_id: link_id.to_owned(),
            parent,
            trashed,
            volume: self.volume_of(link_id).to_owned(),
        });
    }

    /// The volume a link is in: that of the root above it.
    pub fn volume_of(&self, id: &str) -> &str {
        let mut root = id;
        while let Some(parent) = self.links.get(root).and_then(|l| l.parent.as_deref()) {
            root = parent;
        }
        let mut received = self.received.iter();
        received
            .find(|r| r.root == root)
            .map_or(&self.volume_id, |r| &r.volume)
    }

    /// Whether the account can open this volume.
    pub fn has_volume(&self, id: &str) -> bool {
        let mut received = self.received.iter().filter(|r| r.invitation.is_none());
        self.volume_id == id || received.any(|r| r.volume == id)
    }

    /// A link as the details call returns it, with how it is shared.
    pub fn details(&self, id: &str) -> Option<Value> {
        let mut details = self.links.get(id)?.details();
        if let Some(shared) = self.shares.iter().find(|s| s.link == id) {
            let url = shared.urls.first().map(|url| &url["ShareURLID"]);
            details["Sharing"] = json!({ "ShareID": shared.id, "ShareURLID": url });
        }
        if let Some(received) = self.received.iter().find(|r| r.root == id) {
            // The folder above it, which this account can't open.
            details["Link"]["ParentLinkID"] = json!("not-shared");
            details["Sharing"] = json!({ "ShareID": received.share_id(), "ShareURLID": null });
            details["Membership"] = json!({
                "Permissions": received.role, "InviterEmail": received.share["Creator"],
                "MemberID": received.share["Memberships"][0]["MemberID"],
            });
        }
        Some(details)
    }

    /// The cursor clients start from.
    pub fn latest_event_id(&self) -> String {
        self.events
            .last()
            .map_or_else(|| "event-0".to_owned(), |e| e.id.clone())
    }

    /// Another non-trashed child of `parent` with this hash, if any.
    pub fn sibling_with_hash(
        &self,
        parent: &str,
        hash: &str,
        except: Option<&str>,
    ) -> Option<&Link> {
        self.links.values().find(|l| {
            l.parent.as_deref() == Some(parent)
                && l.hash == hash
                && l.state != 2
                && Some(l.id.as_str()) != except
        })
    }

    /// Deletes a link and everything under it, with delete events.
    pub fn delete_tree(&mut self, id: &str) {
        let children: Vec<String> = self
            .links
            .values()
            .filter(|l| l.parent.as_deref() == Some(id))
            .map(|l| l.id.clone())
            .collect();
        for child in children {
            self.delete_tree(&child);
        }
        self.push_event(0, id);
        self.links.remove(id);
    }

    pub fn add_seed(&mut self, seed: LinkSeed) {
        let mut link = Link::new(seed.id.clone(), seed.parent, seed.is_folder, self.now);
        link.name = seed.name;
        link.hash = seed.hash;
        if !seed.is_folder {
            link.content_key_packet = Some("content-key-packet".to_owned());
            link.revisions.push(Revision {
                id: format!("{}-rev", seed.id),
                state: 1,
                create_time: self.now,
                ..Revision::default()
            });
        }
        self.links.insert(seed.id, link);
    }
}
