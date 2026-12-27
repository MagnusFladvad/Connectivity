//! Mails, files and contacts, with real keys.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_crypto::{
    AsPublicKeyRef, PrivateKey, SessionKey, Verification, can_encrypt_to, decrypt_card,
    decrypt_mail, encrypt_card, encrypt_mail, export_public_key, file_key, fingerprint,
    import_public_key, import_public_key_bytes, key_for_password, key_for_reader, lock_mail,
    open_file, open_key, public_key_bytes, seal_file, seal_mail, sign_card, verify_signature,
};
use proton_rpgp::{DEFAULT_PROFILE, DataEncoding, Decryptor, KeyGenerator};

/// A modulus Proton signed, from the public tests of `proton-srp`.
const MODULUS: &str = include_str!("data/srp_modulus.asc");

fn key() -> PrivateKey {
    KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id("someone", "someone@example.com")
        .generate()
        .expect("generates")
}

/// What a reader gets: a key packet for them, then the mail.
fn joined(packet: &str, body: &str) -> Vec<u8> {
    let mut whole = BASE64.decode(packet).expect("base64");
    whole.extend(BASE64.decode(body).expect("base64"));
    whole
}

#[test]
fn a_draft_opens_only_for_its_address() {
    let (mine, other) = (key(), key());
    let text = "<p>Hello, Åse 👋</p>";
    let draft = encrypt_mail(text, &mine).expect("encrypts");
    assert!(draft.starts_with("-----BEGIN PGP MESSAGE-----"));
    let senders = [mine.as_public_key().clone()];
    let opened = decrypt_mail(&draft, std::slice::from_ref(&mine), &senders).expect("opens");
    assert_eq!(opened.value, text.as_bytes());
    assert_eq!(opened.verification, Verification::Valid);
    assert!(decrypt_mail(&draft, std::slice::from_ref(&other), &senders).is_err());
    // Someone else's key doesn't make the signature right.
    let wrong = [other.as_public_key().clone()];
    let opened = decrypt_mail(&draft, &[mine], &wrong).expect("opens");
    assert!(matches!(opened.verification, Verification::Invalid(_)));
}

#[test]
fn a_sent_mail_opens_for_each_reader_and_with_the_password() {
    let (sender, reader) = (key(), key());
    let sealed = seal_mail("Hello", &sender).expect("seals");
    let packet = key_for_reader(&sealed.key, reader.as_public_key()).expect("encrypts");
    let senders = [sender.as_public_key().clone()];
    let opened = Decryptor::new(DEFAULT_PROFILE.clone())
        .with_decryption_key(&reader)
        .with_verification_keys(&senders)
        .decrypt(joined(&packet, &sealed.body), DataEncoding::Unarmored)
        .expect("opens");
    assert_eq!(opened.data, b"Hello");
    assert!(opened.verification_result.is_ok());

    let packet = key_for_password(&sealed.key, "secret").expect("encrypts");
    let with = |password: &str| {
        Decryptor::new(DEFAULT_PROFILE.clone())
            .with_passphrase(password)
            .decrypt(joined(&packet, &sealed.body), DataEncoding::Unarmored)
    };
    assert_eq!(with("secret").expect("opens").data, b"Hello");
    assert!(with("wrong").is_err());

    // What Proton gets to send it unencrypted: an AES-256 key.
    assert_eq!(
        BASE64.decode(open_key(&sealed.key)).expect("base64").len(),
        32
    );
}

#[test]
fn a_password_has_all_that_proton_needs() {
    let locked = lock_mail("secret", MODULUS).expect("locks");
    let token = Decryptor::new(DEFAULT_PROFILE.clone())
        .with_passphrase("secret")
        .decrypt(locked.encrypted_token.as_bytes(), DataEncoding::Armored)
        .expect("opens");
    assert_eq!(token.data, locked.token.as_bytes());
    assert_eq!(BASE64.decode(&locked.token).expect("base64").len(), 32);
    assert_eq!(BASE64.decode(&locked.verifier).expect("base64").len(), 256);
    assert!(!locked.salt.is_empty());
    assert!(lock_mail("secret", "no modulus").is_err());
}

#[test]
fn a_file_opens_and_its_key_goes_on_to_readers() {
    let (mine, reader) = (key(), key());
    let content = vec![7_u8; 100_000];
    let sealed = seal_file(&content, &mine).expect("seals");
    let packets = BASE64.encode(&sealed.key_packets);
    let opened_key: SessionKey =
        file_key(&packets, std::slice::from_ref(&mine)).expect("the key opens");
    let mine_public = [mine.as_public_key().clone()];
    let opened = open_file(&sealed.data_packet, &opened_key, None, &mine_public).expect("opens");
    assert_eq!(opened.value, content);
    assert_eq!(opened.verification, Verification::NotSigned);

    let theirs = key_for_reader(&opened_key, reader.as_public_key()).expect("encrypts");
    let their_key = file_key(&theirs, &[reader]).expect("opens for the reader");
    assert_eq!(open_key(&their_key), open_key(&opened_key));
    assert!(file_key("?", &[mine]).is_err());

    let mut damaged = sealed.data_packet.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    assert!(open_file(&damaged, &opened_key, None, &mine_public).is_err());
}

#[test]
fn a_contact_is_the_users_own() {
    let (mine, other) = (key(), key());
    let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Åse\r\nEND:VCARD";
    let signature = sign_card(card, &mine).expect("signs");
    let public = [mine.as_public_key().clone()];
    let check = |card: &str, keys: &[_]| verify_signature(card.as_bytes(), &signature, keys);
    assert_eq!(check(card, &public), Verification::Valid);
    assert!(!check("BEGIN:VCARD", &public).is_valid());
    assert!(!check(card, &[other.as_public_key().clone()]).is_valid());

    let (data, signature) = encrypt_card(card, &mine).expect("encrypts");
    let keys = [mine];
    let opened = decrypt_card(&data, Some(&signature), &keys).expect("opens");
    assert_eq!(opened.value, card.as_bytes());
    assert_eq!(opened.verification, Verification::Valid);
    let unsigned = decrypt_card(&data, None, &keys).expect("opens");
    assert_eq!(unsigned.verification, Verification::NotSigned);
}

#[test]
fn a_public_key_survives_the_way() {
    let mine = key();
    let public = mine.as_public_key();
    let again = import_public_key(&export_public_key(public).expect("writes")).expect("reads");
    assert_eq!(fingerprint(&again), fingerprint(public));
    let bytes = public_key_bytes(public).expect("writes");
    let again = import_public_key_bytes(&bytes).expect("reads");
    assert_eq!(fingerprint(&again).len(), 40);
    assert!(can_encrypt_to(&again));
    assert!(import_public_key_bytes(b"nothing").is_err());
}
