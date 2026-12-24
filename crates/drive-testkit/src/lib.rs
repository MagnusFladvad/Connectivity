//! Test helpers for sharing: another person with real keys, who shares folders
//! with the fake account and can be invited by it.

use proton_api::{ApiClient, LinkId};
use proton_auth::AccountKeys;
use proton_crypto::{
    AsPublicKeyRef, NodeKind, PrivateKey, decrypt_content_key, decrypt_node_key,
    encrypt_invitation, encrypt_name, encrypt_passphrase, generate_hash_key, generate_node_key,
    lock_link, new_link_password,
};
use proton_fake::{FakeProton, ReceivedSeed, RootSeed};
use proton_rpgp::{DEFAULT_PROFILE, DataEncoding, EncryptedMessage, Encryptor, KeyGenerator};
use serde_json::json;

/// What the account may do with something shared with it, as Proton's number.
pub const VIEW: u8 = 4;
/// The same, when it may also change it.
pub const EDIT: u8 = 6;

/// Another person with a Proton account.
#[derive(Debug)]
pub struct Friend {
    /// Their address.
    pub email: String,
    key: PrivateKey,
}

impl Friend {
    /// Someone whose public key Proton knows.
    ///
    /// # Panics
    ///
    /// If making a key fails (it doesn't).
    #[must_use]
    pub fn new(fake: &FakeProton, email: &str) -> Self {
        let key = KeyGenerator::new(DEFAULT_PROFILE.clone())
            .with_user_id("friend", email)
            .generate()
            .expect("a key");
        let public = key
            .as_public_key()
            .export(DataEncoding::Armored)
            .expect("exports");
        let public = String::from_utf8(public).expect("armor is text");
        fake.set_public_keys(email, json!([{ "PublicKey": public, "Flags": 3 }]));
        Self {
            email: email.to_owned(),
            key,
        }
    }

    /// Invites the fake account's first address to a new folder. Returns the
    /// folder's ID.
    #[must_use]
    pub fn invite(&self, fake: &FakeProton, keys: &AccountKeys, name: &str, role: u8) -> String {
        self.share(fake, keys, name, role, true)
    }

    /// The same, but the account accepted already.
    #[must_use]
    pub fn share_folder(
        &self,
        fake: &FakeProton,
        keys: &AccountKeys,
        name: &str,
        role: u8,
    ) -> String {
        self.share(fake, keys, name, role, false)
    }

    fn share(
        &self,
        fake: &FakeProton,
        keys: &AccountKeys,
        name: &str,
        role: u8,
        waiting: bool,
    ) -> String {
        let invited = keys.addresses.first().expect("an address");
        let invited_key = invited.primary();
        let share = generate_node_key(NodeKind::Folder, &self.key, &self.key).expect("share key");
        let root = generate_node_key(NodeKind::Folder, &share.keys.key, &self.key).expect("keys");
        let (hash_key, _) = generate_hash_key(&root.keys.key).expect("hash key");
        let session = &share.keys.passphrase_session_key;
        // Proton gives an invited person the passphrase with their own packet.
        let (passphrase, signature) = encrypt_passphrase(
            share.keys.passphrase.as_bytes(),
            session,
            invited_key,
            &self.key,
        )
        .expect("passphrase");
        let packet =
            encrypt_invitation(session, invited_key.as_public_key(), &self.key).expect("packet");
        fake.add_received(ReceivedSeed {
            share: json!({
                "Type": 2, "State": 1, "Creator": self.email, "Key": share.armored_key,
                "Passphrase": passphrase, "PassphraseSignature": signature,
                "AddressID": invited.id.as_str(),
            }),
            root: RootSeed {
                name: encrypt_name(name, &share.keys.key, None, &self.key).expect("name"),
                node_key: root.armored_key,
                node_passphrase: root.armored_passphrase,
                node_passphrase_signature: root.armored_passphrase_signature,
                node_hash_key: hash_key,
                signature_email: self.email.clone(),
            },
            permissions: role,
            invitation: waiting.then(|| {
                json!({
                    "InviterEmail": self.email, "InviteeEmail": invited.email,
                    "KeyPacket": packet.key_packet, "KeyPacketSignature": packet.signature,
                })
            }),
        })
    }

    /// Makes a public link to a folder, which the fake account saves. `token`
    /// names it in its address. Returns the random password in the address.
    ///
    /// # Panics
    ///
    /// If encrypting fails (it doesn't).
    #[must_use]
    pub fn save_link(
        &self,
        fake: &FakeProton,
        keys: &AccountKeys,
        token: &str,
        name: &str,
        password: &str,
    ) -> String {
        let account = keys.addresses.first().expect("an address").primary();
        let random = new_link_password();
        let share = generate_node_key(NodeKind::Folder, &self.key, &self.key).expect("share key");
        let modulus = include_str!("../../proton-crypto/tests/data/srp_modulus.asc");
        let session = &share.keys.passphrase_session_key;
        let whole = format!("{random}{password}");
        let lock = lock_link(&whole, session, account, modulus).expect("locks");
        let passphrase = with_packet(&share.armored_passphrase, &lock.share_key_packet);
        let passphrase = proton_rpgp::armor::armor_message(passphrase).expect("armors");
        let passphrase = String::from_utf8(passphrase).expect("armor is text");
        fake.add_saved_link(json!({
            "EncryptedUrlPassword": lock.armored_password, "CreateTime": 1_760_000_000,
            "Token": {
                "Token": token, "LinkType": 1, "MIMEType": "Folder",
                "ShareKey": share.armored_key, "SharePassphrase": passphrase,
                "SharePasswordSalt": lock.share_password_salt,
                "Name": encrypt_name(name, &share.keys.key, None, &self.key).expect("name"),
            },
        }));
        random
    }
}

/// Gives a file in the root folder a thumbnail, encrypted and signed as
/// Proton's apps do.
///
/// # Panics
///
/// If the file isn't in the root folder of the account's drive.
pub async fn add_thumbnail(
    fake: &FakeProton,
    api: &ApiClient,
    keys: &AccountKeys,
    file: &LinkId,
    picture: &[u8],
) {
    let owner = keys.addresses.first().expect("an address");
    let my_files = api.my_files().await.expect("the drive");
    let open = |key: &str, passphrase: &str, parents: &[PrivateKey]| {
        decrypt_node_key(key, passphrase, None, parents, &[])
            .expect("opens")
            .value
            .key
    };
    let share = open(&my_files.share.key, &my_files.share.passphrase, &owner.keys);
    let details = api
        .link_details(my_files.volume_id(), std::slice::from_ref(file))
        .await
        .expect("details")
        .remove(0);
    let root = &my_files.link.link;
    let root = open(&root.node_key, &root.node_passphrase, &[share]);
    let node = open(
        &details.link.node_key,
        &details.link.node_passphrase,
        &[root],
    );
    let packet = details.file.expect("a file").content_key_packet;
    let content_key = decrypt_content_key(&packet, None, &node, &[])
        .expect("content key")
        .value;
    let encrypted = Encryptor::new(DEFAULT_PROFILE.clone())
        .with_session_key(content_key.session_key())
        .with_signing_key(owner.primary())
        .encrypt(picture)
        .expect("encrypts");
    let encrypted = encrypted.as_data_packet().expect("data").to_vec();
    fake.store_thumbnail(file.as_str(), encrypted);
}

/// The message with another key packet, as Proton stores it for a link.
fn with_packet(armored: &str, packet: &str) -> Vec<u8> {
    use base64::Engine;
    let message = EncryptedMessage::from_armor(armored.as_bytes()).expect("armor");
    let mut bytes = base64::engine::general_purpose::STANDARD
        .decode(packet)
        .expect("base64");
    bytes.extend(message.as_data_packet().expect("data"));
    bytes
}
