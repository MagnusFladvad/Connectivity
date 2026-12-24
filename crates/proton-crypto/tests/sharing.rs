//! Invitations and public links, with real keys.

use proton_crypto::{
    AsPublicKeyRef, LINK_PASSWORD_LENGTH, NodeKind, PrivateKey, accept_invitation,
    decrypt_link_password, decrypt_name, decrypt_node_key, encrypt_invitation, encrypt_name,
    generate_node_key, generate_share, lock_link, name_session_key, new_link_password,
    open_with_link_password, share_session_key, sign_external_invitation,
    verify_external_invitation, verify_invitation,
};
use proton_rpgp::{DEFAULT_PROFILE, DataEncoding, Decryptor, EncryptedMessage, KeyGenerator};

/// A modulus Proton signed, from the public tests of `proton-srp`.
const MODULUS: &str = include_str!("data/srp_modulus.asc");

fn key() -> PrivateKey {
    KeyGenerator::new(DEFAULT_PROFILE.clone())
        .with_user_id("someone", "someone@example.com")
        .generate()
        .expect("generates")
}

struct Shared {
    owner: PrivateKey,
    parent: PrivateKey,
    node: proton_crypto::NewNodeKey,
    name: String,
    share: proton_crypto::NewShare,
}

fn shared() -> Shared {
    let owner = key();
    let parent = key();
    let node = generate_node_key(NodeKind::File, &parent, &owner).expect("node");
    let name = encrypt_name("plan.txt", &parent, None, &owner).expect("name");
    let session = name_session_key(&name, &parent).expect("session");
    let share = generate_share(
        &node.keys.key,
        &node.keys.passphrase_session_key,
        &session,
        &owner,
    )
    .expect("share");
    Shared {
        owner,
        parent,
        node,
        name,
        share,
    }
}

/// The same encrypted message with other key packets, as Proton hands it to
/// whoever comes in through the share.
fn with_packet(armored: &str, packet: &str) -> Vec<u8> {
    use base64::Engine;
    let message = EncryptedMessage::from_armor(armored.as_bytes()).expect("armor");
    let mut bytes = base64::engine::general_purpose::STANDARD
        .decode(packet)
        .expect("base64");
    bytes.extend(message.as_data_packet().expect("data"));
    bytes
}

#[test]
fn a_share_opens_with_the_item_key_and_the_address_key() {
    let shared = shared();
    for opener in [&shared.owner, &shared.node.keys.key] {
        let opened = decrypt_node_key(
            &shared.share.armored_key,
            &shared.share.armored_passphrase,
            Some(&shared.share.armored_passphrase_signature),
            std::slice::from_ref(opener),
            &[shared.owner.as_public_key().clone()],
        )
        .expect("opens");
        assert!(opened.verification.is_valid());
    }
    let stranger = decrypt_node_key(
        &shared.share.armored_key,
        &shared.share.armored_passphrase,
        None,
        &[shared.parent],
        &[],
    );
    assert!(stranger.is_err());
}

#[test]
fn the_share_key_opens_the_items_name_and_passphrase() {
    let shared = shared();
    let share_key = decrypt_node_key(
        &shared.share.armored_key,
        &shared.share.armored_passphrase,
        None,
        std::slice::from_ref(&shared.owner),
        &[],
    )
    .expect("opens")
    .value
    .key;
    for (armored, packet, expected) in [
        (
            &shared.name,
            &shared.share.name_key_packet,
            b"plan.txt".as_slice(),
        ),
        (
            &shared.node.armored_passphrase,
            &shared.share.passphrase_key_packet,
            shared.node.keys.passphrase.as_bytes(),
        ),
    ] {
        let read = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_key(&share_key)
            .decrypt(&with_packet(armored, packet), DataEncoding::Unarmored)
            .expect("decrypts");
        assert_eq!(read.data, expected);
    }
    assert!(decrypt_name(&shared.name, &share_key, &[]).is_err());
}

#[test]
fn an_invitation_works_only_for_the_invited_and_names_its_sender() {
    let shared = shared();
    let (invitee, stranger) = (key(), key());
    let session = share_session_key(
        &shared.share.armored_passphrase,
        std::slice::from_ref(&shared.owner),
    )
    .expect("session");
    let invitation =
        encrypt_invitation(&session, invitee.as_public_key(), &shared.owner).expect("invites");

    let check = |signer: &PrivateKey| {
        verify_invitation(
            &invitation.key_packet,
            &invitation.signature,
            &[signer.as_public_key().clone()],
        )
    };
    assert!(check(&shared.owner).is_valid());
    assert!(!check(&stranger).is_valid());

    let accept = |who: &PrivateKey| {
        accept_invitation(&invitation.key_packet, std::slice::from_ref(who), who)
    };
    let accepted = accept(&invitee).expect("accepts");
    assert!(accept(&stranger).is_err());
    // The acceptance is signed for its own purpose: it can't pass for an invitation.
    assert!(
        !verify_invitation(
            &invitation.key_packet,
            &accepted,
            &[invitee.as_public_key().clone()]
        )
        .is_valid()
    );
}

#[test]
fn an_external_invitation_is_bound_to_the_address() {
    let shared = shared();
    let session = &shared.share.session_key;
    let keys = [shared.owner.as_public_key().clone()];
    let signature =
        sign_external_invitation(session, "a@example.com", &shared.owner).expect("signs");
    assert!(verify_external_invitation(session, "a@example.com", &signature, &keys).is_valid());
    assert!(!verify_external_invitation(session, "b@example.com", &signature, &keys).is_valid());
    assert!(!verify_external_invitation(session, "a@example.com", "???", &keys).is_valid());
}

#[test]
fn a_link_opens_with_its_password_only() {
    let shared = shared();
    let password = format!("{}my own", new_link_password());
    let lock = lock_link(
        &password,
        &shared.share.session_key,
        &shared.owner,
        MODULUS.trim(),
    )
    .expect("locks");
    let read = decrypt_link_password(&lock.armored_password, std::slice::from_ref(&shared.owner))
        .expect("the owner reads it");
    assert_eq!(read.as_bytes(), password.as_bytes());
    assert!(decrypt_link_password(&lock.armored_password, &[key()]).is_err());

    // What a visitor gets: the passphrase with the password's key packet.
    let passphrase = proton_rpgp::armor::armor_message(with_packet(
        &shared.share.armored_passphrase,
        &lock.share_key_packet,
    ))
    .expect("armors");
    let passphrase = String::from_utf8(passphrase).expect("text");
    let open = |password: &str| {
        open_with_link_password(
            password,
            &lock.share_password_salt,
            &shared.share.armored_key,
            &passphrase,
        )
    };
    assert!(open(&password).is_ok());
    assert!(open(&password[..LINK_PASSWORD_LENGTH]).is_err());
}

#[test]
fn link_passwords_are_letters_and_digits_and_differ() {
    let (one, two) = (new_link_password(), new_link_password());
    assert_eq!(one.len(), LINK_PASSWORD_LENGTH);
    assert!(one.bytes().all(|b| b.is_ascii_alphanumeric()));
    assert_ne!(one, two);
}

#[test]
fn a_modulus_not_signed_by_proton_is_refused() {
    let shared = shared();
    let forged = MODULUS.trim().replacen("W2z5", "W3z5", 1);
    assert!(
        lock_link(
            "password",
            &shared.share.session_key,
            &shared.owner,
            &forged
        )
        .is_err()
    );
}
