//! The fake account and the helpers that build it.

use std::sync::Arc;

use account_guard::OpenGate;
use proton_api::{AddressId, ApiClient, ApiClientConfig};
use proton_auth::{AccountKeys, BrowserLogin};
use proton_crypto::{
    AsPublicKeyRef, NodeKind, PrivateKey, encrypt_name, generate_hash_key, generate_node_key,
    key_passphrase,
};
use proton_fake::{Account, FakeProton, RootSeed};
use proton_rpgp::{DEFAULT_PROFILE, DataEncoding, Encryptor, KeyGenerator, Signer};
use serde_json::json;

/// The test account's email.
pub const EMAIL: &str = "tester@proton.me";
/// The test account's password.
pub const PASSWORD: &str = "correct horse battery staple";
/// The user key's salt (16 bytes, base64).
pub const SALT: &str = "c2FsdHNhbHRzYWx0c2FsdA==";
/// The address that owns the drive.
pub const ADDRESS_ID: &str = "address-1";

fn armor(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("armor is UTF-8")
}

fn new_key() -> PrivateKey {
    KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id("tester", EMAIL)
        .generate()
        .expect("key generation")
}

/// Starts a fake Proton with a real account and an empty, real drive.
///
/// # Panics
///
/// If key generation fails (it doesn't).
pub async fn start() -> FakeProton {
    let passphrase = key_passphrase(PASSWORD, SALT).expect("bcrypt");
    let user_key = new_key();
    let address_key = new_key();
    let token = b"0123456789abcdef0123456789abcdef";
    let locked_user = armor(
        user_key
            .export(
                &DEFAULT_PROFILE,
                passphrase.as_bytes(),
                DataEncoding::Armored,
            )
            .expect("export"),
    );
    let locked_address = armor(
        address_key
            .export(&DEFAULT_PROFILE, token, DataEncoding::Armored)
            .expect("export"),
    );
    let encrypted_token = armor(
        Encryptor::new(DEFAULT_PROFILE.clone())
            .with_encryption_key(user_key.as_public_key())
            .encrypt(token)
            .and_then(|m| m.armor())
            .expect("token"),
    );
    let token_signature = armor(
        Signer::new(DEFAULT_PROFILE.clone())
            .with_signing_key(&user_key)
            .sign_detached(token, DataEncoding::Armored)
            .expect("signature"),
    );

    // Volume bootstrap as Proton's SDK does it (`generateVolumeBootstrap`): a
    // share key for the address key, a root folder key for the share key.
    let share = generate_node_key(NodeKind::Folder, &address_key, &address_key).expect("share key");
    let root =
        generate_node_key(NodeKind::Folder, &share.keys.key, &address_key).expect("root key");
    let root_name = encrypt_name("root", &share.keys.key, None, &address_key).expect("root name");
    let (root_hash_key, _) = generate_hash_key(&root.keys.key).expect("hash key");

    let account = Account {
        username: EMAIL.to_owned(),
        user: json!({
            "ID": "user-1", "Name": "tester",
            "Keys": [{ "ID": "uk1", "PrivateKey": locked_user, "Primary": 1, "Active": 1 }],
        }),
        addresses: json!([{
            "ID": ADDRESS_ID, "Email": EMAIL, "Status": 1,
            "Keys": [{ "ID": "ak1", "PrivateKey": locked_address, "Token": encrypted_token,
                       "Signature": token_signature, "Primary": 1, "Active": 1, "Flags": 3 }],
        }]),
        share: json!({
            "ShareID": "share-1",
            "CreatorEmail": EMAIL,
            "Key": share.armored_key,
            "Passphrase": share.armored_passphrase,
            "PassphraseSignature": share.armored_passphrase_signature,
            "AddressID": ADDRESS_ID,
        }),
        ..Account::default()
    };
    let fake = FakeProton::start_with(account).await;
    fake.set_root(RootSeed {
        name: root_name,
        node_key: root.armored_key,
        node_passphrase: root.armored_passphrase,
        node_passphrase_signature: root.armored_passphrase_signature,
        node_hash_key: root_hash_key,
        signature_email: EMAIL.to_owned(),
    });
    fake
}

/// A client for the fake, without a session.
///
/// # Panics
///
/// If the HTTP client can't be built.
#[must_use]
pub fn client(fake: &FakeProton) -> ApiClient {
    ApiClient::new(ApiClientConfig::new(fake.base_url()), Arc::new(OpenGate)).expect("client")
}

/// Plays the browser for a sign-in link: signs in to the test account and
/// approves it, as Proton's sign-in page does.
///
/// # Panics
///
/// If the link isn't a waiting sign-in.
pub fn approve_sign_in(fake: &FakeProton, url: &str) {
    let key_password = key_passphrase(PASSWORD, SALT).expect("bcrypt");
    let key_password = std::str::from_utf8(key_password.as_bytes()).expect("bcrypt output is text");
    assert!(
        fake.approve_sign_in_link(url, key_password),
        "not a waiting sign-in: {url}"
    );
}

/// Signs in with the real flow and unlocks the keys.
///
/// # Panics
///
/// If signing in or unlocking fails.
pub async fn signed_in(fake: &FakeProton) -> (ApiClient, AccountKeys) {
    let api = client(fake);
    let sign_in = BrowserLogin::start(&api).await.expect("sign-in starts");
    approve_sign_in(fake, sign_in.url());
    let passphrases = sign_in.poll(&api).await.expect("asks").expect("approved");
    let keys = proton_auth::unlock_account(&api, &passphrases)
        .await
        .expect("unlock");
    assert!(
        keys.address(&AddressId::new(ADDRESS_ID)).is_some(),
        "the drive's address unlocked"
    );
    (api, keys)
}

/// Adds a computer called `name` to the fake account, with real keys. Returns
/// the ID of the folder that holds its synced folders.
///
/// # Panics
///
/// If the account's address isn't unlocked, or key generation fails.
#[must_use]
pub fn add_computer(fake: &FakeProton, keys: &AccountKeys, name: &str) -> String {
    let address = keys
        .address(&AddressId::new(ADDRESS_ID))
        .expect("the drive's address")
        .primary();
    let share = generate_node_key(NodeKind::Folder, address, address).expect("share key");
    let root = generate_node_key(NodeKind::Folder, &share.keys.key, address).expect("root key");
    let (hash_key, _) = generate_hash_key(&root.keys.key).expect("hash key");
    fake.add_computer(
        3,
        json!({
            "Type": 3, "State": 1, "Creator": EMAIL,
            "Key": share.armored_key,
            "Passphrase": share.armored_passphrase,
            "PassphraseSignature": share.armored_passphrase_signature,
            "AddressID": ADDRESS_ID,
            "Memberships": [],
        }),
        RootSeed {
            name: encrypt_name(name, &share.keys.key, None, address).expect("name"),
            node_key: root.armored_key,
            node_passphrase: root.armored_passphrase,
            node_passphrase_signature: root.armored_passphrase_signature,
            node_hash_key: hash_key,
            signature_email: EMAIL.to_owned(),
        },
    )
}
