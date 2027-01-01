//! What Drive reads but doesn't make: computers, thumbnails and saved links.
//! Proton's own apps make them, and so do the tests, with the same calls.

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::FutureExt;
use proton_api::{
    ApiClient, LinkId, NewComputer, NewComputerFolder, NewComputerShare, NewSmallFile,
};
use proton_auth::AddressKeys;
use proton_crypto::{FileXattr, NodeKind, PrivateKey, Secret};
use sha1::{Digest, Sha1};

use crate::TestAccount;

/// Makes things in the test account's drive.
pub struct Maker {
    api: Arc<ApiClient>,
    /// The address that signs.
    address: AddressKeys,
    address_key_id: String,
}

impl Maker {
    /// For the test account.
    ///
    /// # Panics
    ///
    /// If its keys can't be read.
    pub async fn new(account: &TestAccount) -> Self {
        let (api, keys) = account.proton().await;
        let signs = api
            .my_files()
            .await
            .expect("My files opens")
            .share
            .address_id;
        let address = keys.address(&signs).expect("its address").clone();
        let listed = api.addresses().await.expect("lists the addresses");
        let stored = listed.into_iter().find(|address| address.id == signs);
        let mut stored_keys = stored.expect("its address").keys.into_iter();
        let primary = stored_keys.find(|key| key.primary == 1);
        Self {
            api,
            address,
            address_key_id: primary.expect("a primary key").id,
        }
    }

    /// Runs a test with a new computer, given by its ID, and then removes that
    /// computer, also when the test fails.
    ///
    /// # Panics
    ///
    /// If the test does, or if the computer can't be made or removed.
    pub async fn with_computer(&self, name: &str, test: impl AsyncFnOnce(&str)) {
        let signer = self.address.primary();
        let made = |kind, parent: &PrivateKey| {
            proton_crypto::generate_node_key(kind, parent, signer).expect("a key")
        };
        let share = made(NodeKind::Folder, signer);
        let folder = made(NodeKind::Folder, &share.keys.key);
        let name = proton_crypto::encrypt_name(name, &share.keys.key, None, signer);
        let hash_key = proton_crypto::generate_hash_key(&folder.keys.key);
        let computer = NewComputer {
            share: NewComputerShare {
                address_id: self.address.id.clone(),
                address_key_id: self.address_key_id.clone(),
                key: share.armored_key,
                passphrase: share.armored_passphrase,
                passphrase_signature: share.armored_passphrase_signature,
            },
            folder: NewComputerFolder {
                name: name.expect("a name"),
                node_key: folder.armored_key,
                node_passphrase: folder.armored_passphrase,
                node_passphrase_signature: folder.armored_passphrase_signature,
                node_hash_key: hash_key.expect("a hash key").0,
            },
        };
        let made = self.api.create_computer(&computer).await;
        let id = made.expect("the computer is made");
        let outcome = AssertUnwindSafe(test(&id)).catch_unwind().await;
        let left = self.api.computers().await.expect("lists the computers");
        if left.iter().any(|computer| computer.id == id) {
            // The list may still show a computer that the test just removed.
            match self.api.remove_computer(&id).await {
                Err(error) if error.is_not_found() => {}
                removed => removed.expect("the test's computer is removed"),
            }
        }
        if let Err(panic) = outcome {
            resume_unwind(panic);
        }
    }

    /// Saves a public link, as Proton's page does for a visitor who is signed
    /// in. Returns the name to forget it by.
    ///
    /// # Panics
    ///
    /// If it isn't one, or can't be saved.
    pub async fn save_link(&self, url: &str, chosen_password: &str) -> String {
        let (address, random) = url.split_once('#').expect("a link with its password");
        let token = address.rsplit('/').next().expect("a link");
        let whole = format!("{random}{chosen_password}");
        let password = proton_crypto::encrypt_link_password(&whole, self.address.primary());
        let password = password.expect("encrypts");
        self.api
            .save_link(token, &password, &self.address.id, &self.address_key_id)
            .await
            .expect("the link is saved");
        token.to_owned()
    }

    /// Uploads a file with a thumbnail into a folder at the top of My files.
    ///
    /// # Panics
    ///
    /// If it doesn't work.
    pub async fn picture(&self, folder: &LinkId, name: &str, content: &[u8], thumbnail: &[u8]) {
        let my_files = self.api.my_files().await.expect("My files opens");
        let share = &my_files.share;
        let share = opened(&share.key, &share.passphrase, &self.address.keys);
        let top = &my_files.link.link;
        let top = opened(&top.node_key, &top.node_passphrase, &[share]);
        let ids = std::slice::from_ref(folder);
        let details = self.api.link_details(my_files.volume_id(), ids).await;
        let details = details.expect("asks").pop().expect("the folder is there");
        let parent = &details.link;
        let parent = opened(&parent.node_key, &parent.node_passphrase, &[top]);
        let hash_key = details.folder.and_then(|folder| folder.node_hash_key);
        let hash_key: Secret =
            proton_crypto::decrypt_hash_key(&hash_key.expect("a folder"), &parent, &[])
                .expect("the hash key opens")
                .value;

        let signer = self.address.primary();
        let new = proton_crypto::generate_node_key(NodeKind::File, &parent, signer);
        let new = new.expect("a key");
        let node_key = &new.keys.key;
        let key = proton_crypto::generate_content_key(node_key).expect("a content key");
        let block = proton_crypto::encrypt_block(content, &key.key, node_key, signer);
        let block = block.expect("encrypts");
        let thumbnail = proton_crypto::encrypt_thumbnail(thumbnail, &key.key, signer);
        let thumbnail = thumbnail.expect("encrypts");
        // Thumbnails come first in what is signed.
        let hashes = [proton_crypto::block_hash(&thumbnail), block.hash];
        let signature =
            proton_crypto::sign_manifest(&proton_crypto::manifest(&hashes), signer).expect("signs");
        let packet = BASE64.decode(&key.key_packet).expect("base64");
        let code = &packet[packet.len() - 32..];
        let token = proton_crypto::verification_token(code, &block.data);
        let size = u64::try_from(content.len()).expect("a size");
        let sha1 = hex::encode(Sha1::digest(content));
        let about = FileXattr::new(1_761_136_496, 0, size, vec![size], sha1).to_json();
        let metadata = NewSmallFile {
            parent_link_id: folder.clone(),
            name: proton_crypto::encrypt_name(name, &parent, None, signer).expect("a name"),
            name_hash: proton_crypto::lookup_hash(name, hash_key.as_bytes()),
            node_key: new.armored_key,
            node_passphrase: new.armored_passphrase,
            node_passphrase_signature: new.armored_passphrase_signature,
            signature_email: self.address.email.clone(),
            mime_type: "image/png".to_owned(),
            content_key_packet: key.key_packet,
            content_key_packet_signature: key.armored_signature,
            manifest_signature: signature,
            content_block_enc_signature: Some(block.enc_signature),
            content_block_verification_token: Some(proton_api::encode_token(&token)),
            xattr: proton_crypto::encrypt_xattr(&about, node_key, signer).expect("encrypts"),
        };
        let (block, thumbnail) = (block.data.into(), thumbnail.into());
        self.api
            .upload_small_file(
                my_files.volume_id(),
                &metadata,
                Some(block),
                Some(thumbnail),
            )
            .await
            .expect("uploads");
    }
}

fn opened(key: &str, passphrase: &str, parents: &[PrivateKey]) -> PrivateKey {
    proton_crypto::decrypt_node_key(key, passphrase, None, parents, &[])
        .expect("the key opens")
        .value
        .key
}
