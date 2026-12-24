//! Random and damaged input to everything that opens: what Connectivity sealed on
//! this computer and what comes from Proton or a
//! sign-in (names, blocks, the browser's hand-over). Nothing panics, and
//! nothing damaged opens as something else: our own formats refuse any
//! change; PGP ignores a few bytes that carry no meaning (the format byte in
//! front of a Curve25519 key, a key ID), so there a damaged message may
//! still give the very same content, verified, but never other content. Each
//! test has a fixed seed, so a failure repeats.

use proton_crypto::{
    NodeKind, PrivateKey, decrypt_block, decrypt_content_key, decrypt_fork_payload, decrypt_name,
    encrypt_block, encrypt_name, generate_content_key, generate_node_key, new_fork_key,
};
use proton_rpgp::{AsPublicKeyRef, DEFAULT_PROFILE, KeyGenerator};
use rand::rngs::StdRng;
use rand::{Rng, RngCore, SeedableRng};

/// The characters of base64.
const BASE64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Rounds for what's cheap; what goes through PGP gets fewer.
const ROUNDS: usize = 2000;
const PGP_ROUNDS: usize = 200;

fn new_key() -> PrivateKey {
    KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id("test", "test@example.com")
        .generate()
        .expect("key generation")
}

fn noise(rng: &mut StdRng, max: usize) -> Vec<u8> {
    let mut bytes = vec![0; rng.random_range(0..=max)];
    rng.fill_bytes(&mut bytes);
    bytes
}

/// `bytes` (not empty) with one to three bytes changed, cut short or grown.
fn damaged(rng: &mut StdRng, bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    match rng.random_range(0..3) {
        0 => {
            for _ in 0..rng.random_range(1..=3) {
                let at = rng.random_range(0..out.len());
                out[at] ^= rng.random_range(1..=u8::MAX);
            }
        }
        1 => out.truncate(rng.random_range(0..out.len())),
        _ => {
            let more = noise(rng, 16);
            out.extend(more);
            out.push(rng.random());
        }
    }
    out
}

/// An armored PGP message with one character of its body changed to another
/// base64 character: not the armor lines, the checksum (which PGP readers may
/// ignore) or the last line (whose last bits may be padding).
fn damaged_armor(rng: &mut StdRng, armored: &str) -> String {
    let lines: Vec<&str> = armored.lines().collect();
    let body: Vec<usize> = (0..lines.len())
        .filter(|&i| {
            let line = lines[i];
            !line.is_empty()
                && !line.starts_with("-----")
                && !line.starts_with('=')
                && !line.contains(':')
                && lines
                    .get(i + 1)
                    .is_some_and(|next| !next.starts_with('=') && !next.starts_with("-----"))
        })
        .collect();
    let line = body[rng.random_range(0..body.len())];
    let mut chars: Vec<char> = lines[line].chars().collect();
    let at = rng.random_range(0..chars.len());
    let replacement = loop {
        let candidate = char::from(BASE64[rng.random_range(0..BASE64.len())]);
        if candidate != chars[at] {
            break candidate;
        }
    };
    chars[at] = replacement;
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
    out[line] = chars.into_iter().collect();
    out.join("\n")
}

#[test]
fn names_and_blocks_from_proton_damaged_dont_decrypt() {
    let mut rng = StdRng::seed_from_u64(7);
    let (parent, signer) = (new_key(), new_key());
    let verifier = [signer.as_public_key().clone()];
    let armored = encrypt_name("Rapport 2026 — æøå.pdf", &parent, None, &signer).expect("name");
    let node = generate_node_key(NodeKind::File, &parent, &signer).expect("node");
    let content = generate_content_key(&node.keys.key).expect("content key");
    let content_key = decrypt_content_key(
        &content.key_packet,
        Some(&content.armored_signature),
        &node.keys.key,
        &[],
    )
    .expect("content key")
    .value;
    let block = encrypt_block(b"some file content", &content.key, &node.keys.key, &signer)
        .expect("block")
        .data;
    let name_kept = |armored: &str| match decrypt_name(armored, &parent, &verifier) {
        Err(_) => true,
        Ok(name) => name.value == "Rapport 2026 — æøå.pdf" && name.verification.is_valid(),
    };
    for round in 0..PGP_ROUNDS {
        let bad = damaged_armor(&mut rng, &armored);
        assert!(
            name_kept(&bad),
            "round {round}: damaged, a name other than the one sent"
        );
        let random = String::from_utf8_lossy(&noise(&mut rng, 300)).into_owned();
        assert!(decrypt_name(&random, &parent, &verifier).is_err());
        let bad = damaged(&mut rng, &block);
        let kept = match decrypt_block(&bad, &content_key) {
            Err(_) => true,
            Ok(plain) => plain.as_slice() == b"some file content",
        };
        assert!(kept, "round {round}: damaged, other content");
        assert!(decrypt_block(&noise(&mut rng, 300), &content_key).is_err());
    }
}

#[test]
fn a_random_sign_in_hand_over_is_refused() {
    let mut rng = StdRng::seed_from_u64(8);
    let key = new_fork_key();
    for _ in 0..ROUNDS {
        let raw = noise(&mut rng, 400);
        assert!(decrypt_fork_payload(&key, &base64_of(&raw)).is_err());
        let text = String::from_utf8_lossy(&raw).into_owned();
        assert!(decrypt_fork_payload(&key, &text).is_err());
    }
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
