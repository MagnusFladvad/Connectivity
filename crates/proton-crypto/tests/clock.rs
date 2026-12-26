//! Keys and signatures are dated by Proton's clock, not this computer's. Alone
//! in its file, because the clock is one for the whole program.

use proton_crypto::{AsPublicKeyRef, NodeKind, generate_hash_key, generate_node_key, proton_said};
use proton_rpgp::{CheckUnixTime, DEFAULT_PROFILE, DataEncoding, Decryptor, KeyGenerator};
use proton_rpgp::{PrivateKey, UnixTime};

/// Whether a new folder's key can be used at a time, as Proton checks it.
fn works_at(parent: &PrivateKey, seconds: u64) -> bool {
    let node = generate_node_key(NodeKind::Folder, parent, parent).expect("a key");
    let (hash_key, _) = generate_hash_key(&node.keys.key).expect("a hash key");
    let opened = Decryptor::new(DEFAULT_PROFILE.clone())
        .with_decryption_key(&node.keys.key)
        .with_verification_key(node.keys.key.as_public_key())
        .at_date(CheckUnixTime::enable(UnixTime::new(seconds)))
        .decrypt(hash_key.as_bytes(), DataEncoding::Armored);
    opened.is_ok_and(|opened| opened.verification_result.is_ok())
}

#[test]
fn keys_are_dated_by_protons_clock() {
    // An old key, as an account's is.
    let parent = KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id("test", "test@example.com")
        .at_date(UnixTime::new(1_700_000_000))
        .generate()
        .expect("a key");
    // Proton's clock is far behind this computer's.
    let proton = 1_761_136_496;
    assert!(!works_at(&parent, proton), "dated by this computer");
    proton_said("Wed, 22 Oct 2025 12:34:56 GMT");
    assert!(works_at(&parent, proton));
    // It never goes back, and what isn't a date changes nothing.
    proton_said("Wed, 22 Oct 2025 12:34:55 GMT");
    proton_said("yesterday");
    assert!(works_at(&parent, proton));
    assert!(!works_at(&parent, proton - 1));
}
