//! Calendar keys and the parts of events, with real keys.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_crypto::{
    AsPublicKeyRef, PrivateKey, PublicKey, Verification, decrypt_part, encrypt_part,
    enter_calendar, generate_calendar_key, generate_event_key, open_calendar_passphrase,
    open_event_key, seal_event_key, sign_part, unlock_calendar_key, verify_part,
};
use proton_rpgp::{DEFAULT_PROFILE, DataEncoding, EncryptedMessage, KeyGenerator, Signer};

const PART: &str = "BEGIN:VEVENT\r\nUID:a@proton.me\r\nSUMMARY:Dinner \r\nEND:VEVENT";

fn key() -> PrivateKey {
    KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id("someone", "someone@example.com")
        .generate()
        .expect("generates")
}

fn public(key: &PrivateKey) -> Vec<PublicKey> {
    vec![key.as_public_key().clone()]
}

/// The passphrase as Proton hands it back: both packets in one armored message.
fn passphrase_message(key_packet: &str, data_packet: &str) -> String {
    let mut bytes = BASE64.decode(key_packet).expect("base64");
    bytes.extend(BASE64.decode(data_packet).expect("base64"));
    let armored = EncryptedMessage::from_bytes(&bytes)
        .expect("a message")
        .armor()
        .expect("armors");
    String::from_utf8(armored).expect("text")
}

/// A new calendar's unlocked key.
fn calendar(address: &PrivateKey) -> PrivateKey {
    let new = generate_calendar_key(address).expect("makes a key");
    let passphrase = open_calendar_passphrase(
        &passphrase_message(&new.key_packet, &new.data_packet),
        &new.armored_signature,
        std::slice::from_ref(address),
        &public(address),
    )
    .expect("opens");
    unlock_calendar_key(&new.armored_key, &passphrase).expect("unlocks")
}

#[test]
fn a_new_calendar_opens_only_for_its_owner() {
    let (owner, stranger) = (key(), key());
    let new = generate_calendar_key(&owner).expect("makes a key");
    let message = passphrase_message(&new.key_packet, &new.data_packet);
    let open = |keys: &PrivateKey, signers: &PrivateKey| {
        open_calendar_passphrase(
            &message,
            &new.armored_signature,
            std::slice::from_ref(keys),
            &public(signers),
        )
    };
    let passphrase = open(&owner, &owner).expect("opens");
    assert!(unlock_calendar_key(&new.armored_key, &passphrase).is_ok());
    assert!(open(&stranger, &owner).is_err());
    // One that somebody else signed is refused.
    assert!(open(&owner, &stranger).is_err());
    let other = generate_calendar_key(&owner).expect("makes a key");
    assert!(unlock_calendar_key(&other.armored_key, &passphrase).is_err());
}

#[test]
fn an_event_is_read_with_the_calendar_key() {
    let owner = key();
    let calendar = calendar(&owner);
    let (session, packet) = generate_event_key(&calendar).expect("makes a key");
    let part = encrypt_part(PART, &session, &owner).expect("encrypts");
    assert!(!part.data.contains("Dinner"));

    let opened = open_event_key(&packet, std::slice::from_ref(&calendar)).expect("opens");
    let signature = Some(part.armored_signature.as_str());
    let read = |signer: &PrivateKey| {
        decrypt_part(&part.data, signature, &opened, &public(signer)).expect("decrypts")
    };
    assert_eq!(read(&owner).value, PART);
    assert!(read(&owner).verification.is_valid());
    assert!(matches!(
        read(&calendar).verification,
        Verification::Invalid(_)
    ));
    let unsigned = decrypt_part(&part.data, None, &opened, &[]).expect("decrypts");
    assert_eq!(unsigned.verification, Verification::NotSigned);
    assert!(open_event_key(&packet, &[owner]).is_err());
}

#[test]
fn an_event_can_move_to_another_calendar() {
    let owner = key();
    let (from, to) = (calendar(&owner), calendar(&owner));
    let (session, _) = generate_event_key(&from).expect("makes a key");
    let part = encrypt_part(PART, &session, &owner).expect("encrypts");
    let packet = seal_event_key(&session, &to).expect("encrypts");
    let opened = open_event_key(&packet, &[to]).expect("opens");
    let read = decrypt_part(&part.data, None, &opened, &[]).expect("decrypts");
    assert_eq!(read.value, PART);
}

#[test]
fn a_changed_text_is_noticed() {
    let owner = key();
    let signature = sign_part(PART, &owner).expect("signs");
    let check = |text: &str| verify_part(text, Some(&signature), &public(&owner));
    assert!(check(PART).is_valid());
    assert!(!check(&PART.replace("Dinner", "Lunch")).is_valid());
    assert!(!verify_part(PART, Some("not a signature"), &public(&owner)).is_valid());
}

#[test]
fn an_old_signature_without_spaces_at_line_ends_counts() {
    let owner = key();
    let old = "UID:a\nSUMMARY:Dinner\nEND:VEVENT";
    let signature = Signer::new(DEFAULT_PROFILE.clone())
        .with_signing_key(&owner)
        .as_utf8()
        .sign_detached(old.as_bytes(), DataEncoding::Armored)
        .expect("signs");
    let signature = String::from_utf8(signature).expect("text");
    let text = "UID:a\r\nSUMMARY:Dinner \r\nEND:VEVENT";
    assert!(verify_part(text, Some(&signature), &public(&owner)).is_valid());
}

#[test]
fn a_public_calendar_can_be_joined() {
    let (proton, member) = (key(), key());
    // What Proton hands out: the passphrase, and the key it is encrypted with.
    let passphrase = "a passphrase";
    let (session, _) = generate_event_key(&proton).expect("makes a key");
    let encrypted = encrypt_part(passphrase, &session, &proton).expect("encrypts");
    let session = BASE64.encode(session.export_bytes());

    let entry = enter_calendar(passphrase, &session, &member).expect("enters");
    let opened = open_calendar_passphrase(
        &passphrase_message(&entry.key_packet, &encrypted.data),
        &entry.armored_signature,
        std::slice::from_ref(&member),
        &public(&member),
    )
    .expect("opens");
    assert_eq!(opened.as_bytes(), passphrase.as_bytes());
    for bad in ["c2hvcnQ=", "no base64!"] {
        assert!(enter_calendar(passphrase, bad, &member).is_err(), "{bad}");
    }
}

#[test]
fn damaged_input_is_refused() {
    let owner = key();
    let calendar = calendar(&owner);
    let (session, packet) = generate_event_key(&calendar).expect("makes a key");
    let part = encrypt_part(PART, &session, &owner).expect("encrypts");
    let data = BASE64.decode(&part.data).expect("base64");
    let key_packet = BASE64.decode(&packet).expect("base64");
    for at in (0..data.len()).step_by(7) {
        let mut damaged = data.clone();
        damaged[at] ^= 0x55;
        let damaged = BASE64.encode(damaged);
        assert!(decrypt_part(&damaged, None, &session, &[]).is_err(), "{at}");
        let cut = BASE64.encode(&data[..at]);
        assert!(decrypt_part(&cut, None, &session, &[]).is_err(), "{at}");
    }
    for at in 0..key_packet.len() {
        let cut = BASE64.encode(&key_packet[..at]);
        let opened = open_event_key(&cut, std::slice::from_ref(&calendar));
        assert!(opened.is_err(), "{at}");
    }
}
