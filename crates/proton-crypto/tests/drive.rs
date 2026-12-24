//! Round trips for every recipe in `proton-crypto`, plus the checks that must fail.

use proton_crypto::{
    CryptoError, FileXattr, NodeKind, PrivateKey, PublicKey, Verification, decrypt_block,
    decrypt_content_key, decrypt_hash_key, decrypt_name, decrypt_node_key, decrypt_thumbnail,
    decrypt_xattr, encrypt_block, encrypt_name, encrypt_passphrase, encrypt_thumbnail,
    encrypt_xattr, generate_content_key, generate_hash_key, generate_node_key, import_public_key,
    key_passphrase, lookup_hash, manifest, name_session_key, sign_manifest, unlock_address_key,
    unlock_user_key, verification_token, verify_manifest,
};
use proton_rpgp::{AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Encryptor, KeyGenerator, Signer};

fn new_key() -> PrivateKey {
    KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id("test", "test@example.com")
        .generate()
        .expect("key generation")
}

fn public(key: &PrivateKey) -> PublicKey {
    key.as_public_key().clone()
}

fn locked(key: &PrivateKey, passphrase: &[u8]) -> String {
    String::from_utf8(
        key.export(&DEFAULT_PROFILE, passphrase, DataEncoding::Armored)
            .expect("export"),
    )
    .expect("armor is UTF-8")
}

/// A share-like root: parent key plus the address key that signs everything.
fn root() -> (PrivateKey, PrivateKey) {
    (new_key(), new_key())
}

// --- Account keys ---------------------------------------------------------

#[test]
fn user_key_unlocks_with_the_derived_passphrase_only() {
    // 16-byte salt, base64.
    let salt = "c2FsdHNhbHRzYWx0c2FsdA==";
    let passphrase = key_passphrase("hunter2", salt).expect("bcrypt");
    assert_eq!(
        passphrase.as_bytes().len(),
        31,
        "bcrypt output without the 29-char prefix"
    );
    let user_key = new_key();
    let armored = locked(&user_key, passphrase.as_bytes());
    unlock_user_key(&armored, &passphrase).expect("right password unlocks");
    let wrong = key_passphrase("hunter3", salt).expect("bcrypt");
    assert!(matches!(
        unlock_user_key(&armored, &wrong),
        Err(CryptoError::WrongPassphrase)
    ));
}

#[test]
fn address_key_unlocks_through_its_signed_token() {
    let user_key = new_key();
    let address_key = new_key();
    let token = b"random-address-key-passphrase";
    let armored = locked(&address_key, token);
    let encrypted_token = String::from_utf8(
        Encryptor::new(DEFAULT_PROFILE.clone())
            .with_encryption_key(user_key.as_public_key())
            .encrypt(token)
            .and_then(|m| m.armor())
            .expect("encrypt token"),
    )
    .expect("UTF-8");
    let signature = String::from_utf8(
        Signer::new(DEFAULT_PROFILE.clone())
            .with_signing_key(&user_key)
            .sign_detached(token, DataEncoding::Armored)
            .expect("sign token"),
    )
    .expect("UTF-8");
    let users = [user_key.clone()];
    unlock_address_key(
        &armored,
        Some(&encrypted_token),
        Some(&signature),
        &users,
        None,
    )
    .expect("unlocks");

    let forged = String::from_utf8(
        Signer::new(DEFAULT_PROFILE.clone())
            .with_signing_key(&new_key())
            .sign_detached(token, DataEncoding::Armored)
            .expect("sign"),
    )
    .expect("UTF-8");
    assert!(
        unlock_address_key(
            &armored,
            Some(&encrypted_token),
            Some(&forged),
            &users,
            None
        )
        .is_err(),
        "a token signed by someone else is refused"
    );
}

// --- Node keys and names ----------------------------------------------------

#[test]
fn node_key_round_trips_and_verifies() {
    let (parent, signer) = root();
    let new = generate_node_key(NodeKind::Folder, &parent, &signer).expect("generate");
    assert!(new.armored_key.contains("BEGIN PGP PRIVATE KEY BLOCK"));
    let decrypted = decrypt_node_key(
        &new.armored_key,
        &new.armored_passphrase,
        Some(&new.armored_passphrase_signature),
        std::slice::from_ref(&parent),
        &[public(&signer)],
    )
    .expect("decrypts");
    assert_eq!(decrypted.verification, Verification::Valid);
    assert_eq!(decrypted.value.passphrase, new.keys.passphrase);
    assert_eq!(
        decrypted.value.passphrase.as_bytes().len(),
        44,
        "32 bytes as base64"
    );

    let stranger = decrypt_node_key(
        &new.armored_key,
        &new.armored_passphrase,
        Some(&new.armored_passphrase_signature),
        std::slice::from_ref(&parent),
        &[public(&new_key())],
    )
    .expect("still decrypts");
    assert!(
        matches!(stranger.verification, Verification::Invalid(_)),
        "but isn't verified"
    );
}

#[test]
fn file_keys_are_aead_and_folder_keys_are_not() {
    let (parent, signer) = root();
    let file = generate_node_key(NodeKind::File, &parent, &signer).expect("file key");
    let folder = generate_node_key(NodeKind::Folder, &parent, &signer).expect("folder key");
    let file_content = generate_content_key(&file.keys.key).expect("content key");
    let folder_content = generate_content_key(&folder.keys.key).expect("content key");
    assert!(
        file_content.key.session_key().is_seipdv2_aead(),
        "file content uses AEAD"
    );
    assert!(
        !folder_content.key.session_key().is_seipdv2_aead(),
        "non-AEAD keys get SEIPDv1"
    );
}

#[test]
fn names_round_trip_and_renames_keep_the_session_key() {
    let (parent, signer) = root();
    let armored = encrypt_name("Rapport 2026 — æøå.pdf", &parent, None, &signer).expect("encrypt");
    let name = decrypt_name(&armored, &parent, &[public(&signer)]).expect("decrypt");
    assert_eq!(name.value, "Rapport 2026 — æøå.pdf");
    assert!(name.verification.is_valid());

    let session = name_session_key(&armored, &parent).expect("session key");
    let renamed = encrypt_name("New name.pdf", &parent, Some(&session), &signer).expect("rename");
    let again = name_session_key(&renamed, &parent).expect("session key");
    assert_eq!(
        session.export_bytes().as_ref(),
        again.export_bytes().as_ref()
    );
    assert_eq!(
        decrypt_name(&renamed, &parent, &[public(&signer)])
            .expect("decrypt")
            .value,
        "New name.pdf"
    );

    let unknown_signer = decrypt_name(&armored, &parent, &[public(&new_key())]).expect("decrypts");
    assert!(!unknown_signer.verification.is_valid());
}

#[test]
fn moving_re_encrypts_name_and_passphrase_for_the_new_parent() {
    let (parent, signer) = root();
    let new_parent = new_key();
    let node = generate_node_key(NodeKind::File, &parent, &signer).expect("node");
    let name = encrypt_name("doc.txt", &parent, None, &signer).expect("name");

    let session = name_session_key(&name, &parent).expect("name session key");
    let moved_name = encrypt_name("doc.txt", &new_parent, Some(&session), &signer).expect("name");
    let (moved_passphrase, moved_signature) = encrypt_passphrase(
        node.keys.passphrase.as_bytes(),
        &node.keys.passphrase_session_key,
        &new_parent,
        &signer,
    )
    .expect("passphrase");

    assert_eq!(
        decrypt_name(&moved_name, &new_parent, &[])
            .expect("decrypt")
            .value,
        "doc.txt"
    );
    let keys = decrypt_node_key(
        &node.armored_key,
        &moved_passphrase,
        Some(&moved_signature),
        std::slice::from_ref(&new_parent),
        &[public(&signer)],
    )
    .expect("new parent decrypts the node key");
    assert!(keys.verification.is_valid());
    assert!(
        decrypt_node_key(&node.armored_key, &moved_passphrase, None, &[parent], &[]).is_err(),
        "the old parent no longer can"
    );
}

#[test]
fn lookup_hash_is_hmac_sha256_hex() {
    // Published HMAC-SHA256 test vector.
    assert_eq!(
        lookup_hash("The quick brown fox jumps over the lazy dog", b"key"),
        "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
    );
}

#[test]
fn hash_keys_round_trip() {
    let (parent, signer) = root();
    let folder = generate_node_key(NodeKind::Folder, &parent, &signer).expect("folder");
    let (armored, hash_key) = generate_hash_key(&folder.keys.key).expect("generate");
    let decrypted = decrypt_hash_key(&armored, &folder.keys.key, &[]).expect("decrypt");
    assert_eq!(decrypted.value, hash_key);
    assert!(
        decrypted.verification.is_valid(),
        "signed by the folder key"
    );
    assert_eq!(
        lookup_hash("a", hash_key.as_bytes()),
        lookup_hash("a", decrypted.value.as_bytes())
    );
}

// --- Content ------------------------------------------------------------------

#[test]
fn blocks_round_trip_through_the_content_key_packet() {
    let (parent, signer) = root();
    let node = generate_node_key(NodeKind::File, &parent, &signer).expect("node");
    let content = generate_content_key(&node.keys.key).expect("content key");
    let decrypted_key = decrypt_content_key(
        &content.key_packet,
        Some(&content.armored_signature),
        &node.keys.key,
        &[],
    )
    .expect("content key decrypts");
    assert!(
        decrypted_key.verification.is_valid(),
        "signed by the node key"
    );

    let blocks: Vec<Vec<u8>> = vec![vec![7u8; 4 * 1024 * 1024], b"tail".to_vec()];
    let mut hashes = Vec::new();
    for plain in &blocks {
        let encrypted =
            encrypt_block(plain, &content.key, &node.keys.key, &signer).expect("encrypt");
        assert!(encrypted.enc_signature.contains("BEGIN PGP MESSAGE"));
        assert_eq!(
            *decrypt_block(&encrypted.data, &decrypted_key.value).expect("decrypt"),
            *plain
        );
        hashes.push(encrypted.hash);
    }
    let manifest = manifest(&hashes);
    assert_eq!(manifest.len(), 64);
    let signature = sign_manifest(&manifest, &signer).expect("sign");
    assert_eq!(
        verify_manifest(&manifest, &signature, &[public(&signer)]),
        Verification::Valid
    );
    let mut tampered = manifest.clone();
    tampered[0] ^= 1;
    assert!(!verify_manifest(&tampered, &signature, &[public(&signer)]).is_valid());
}

#[test]
fn a_content_key_doesnt_decrypt_another_files_blocks() {
    let (parent, signer) = root();
    let a = generate_node_key(NodeKind::File, &parent, &signer).expect("a");
    let b = generate_node_key(NodeKind::File, &parent, &signer).expect("b");
    let key_a = generate_content_key(&a.keys.key).expect("key a");
    let key_b = generate_content_key(&b.keys.key).expect("key b");
    let block = encrypt_block(b"secret", &key_a.key, &a.keys.key, &signer).expect("encrypt");
    assert!(decrypt_block(&block.data, &key_b.key).is_err());
}

#[test]
fn verification_token_is_code_xor_block_prefix_zero_padded() {
    let code = [0xffu8; 32];
    assert_eq!(verification_token(&code, &[0x0f, 0xf0]), {
        let mut expected = vec![0xf0, 0x0f];
        expected.extend([0xff; 30]);
        expected
    });
}

#[test]
fn xattr_round_trips_signed_and_compressed() {
    let (parent, signer) = root();
    let node = generate_node_key(NodeKind::File, &parent, &signer).expect("node");
    let xattr = FileXattr::new(
        1_761_136_496,
        0,
        4,
        vec![4],
        "a94a8fe5ccb19ba61c4c0873d391e987982fbbd3".to_owned(),
    );
    let armored = encrypt_xattr(&xattr.to_json(), &node.keys.key, &signer).expect("encrypt");
    let decrypted = decrypt_xattr(&armored, &node.keys.key, &[public(&signer)]).expect("decrypt");
    assert!(decrypted.verification.is_valid());
    let parsed = FileXattr::from_json(&decrypted.value).expect("JSON");
    assert_eq!(parsed, xattr);
    assert_eq!(parsed.modification_time(), Some(1_761_136_496));
}

#[test]
fn public_keys_import_from_armor_and_check_signatures() {
    let signer = new_key();
    let armored = String::from_utf8(
        signer
            .as_public_key()
            .export(DataEncoding::Armored)
            .expect("export"),
    )
    .expect("armor is UTF-8");
    let imported = import_public_key(&armored).expect("imports");
    let signature = sign_manifest(b"manifest", &signer).expect("sign");
    assert!(verify_manifest(b"manifest", &signature, &[imported]).is_valid());
    assert!(import_public_key("not a key").is_err());
}

/// Every value of each of a block's first bytes, its packet header among
/// them: rPGP panics on an AEAD algorithm it doesn't know, and that must be a
/// refusal, not a crash.
#[test]
fn a_block_with_any_header_byte_changed_is_refused_not_a_crash() {
    let (parent, signer) = (new_key(), new_key());
    let node = generate_node_key(NodeKind::File, &parent, &signer).expect("node");
    let content = generate_content_key(&node.keys.key).expect("content key");
    let block = encrypt_block(b"some file content", &content.key, &node.keys.key, &signer)
        .expect("block")
        .data;
    for at in 0..block.len().min(16) {
        for value in 0..=u8::MAX {
            let mut bad = block.clone();
            bad[at] = value;
            let kept = match decrypt_block(&bad, &content.key) {
                Err(_) => true,
                Ok(plain) => plain.as_slice() == b"some file content",
            };
            assert!(kept, "byte {at} set to {value}: other content");
        }
    }
}

#[test]
fn a_thumbnail_round_trips_and_shows_who_made_it() {
    let (parent, address) = root();
    let node = generate_node_key(NodeKind::File, &parent, &address).expect("a key");
    let content = generate_content_key(&node.keys.key).expect("a content key");
    let encrypted = encrypt_thumbnail(b"picture", &content.key, &address).expect("encrypts");
    let opened = decrypt_thumbnail(&encrypted, &content.key, &[public(&address)]).expect("opens");
    assert_eq!(opened.value, b"picture");
    assert!(opened.verification.is_valid());
    let other = decrypt_thumbnail(&encrypted, &content.key, &[public(&parent)]).expect("opens");
    assert!(!other.verification.is_valid());
}
