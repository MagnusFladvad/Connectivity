//! Signing in and unlocking against the fake server, with real keys built the
//! way Proton stores them.

use std::time::Duration;

use proton_api::AddressId;
use proton_auth::{AuthError, BrowserLogin, KeyPassphrases, unlock_account};
use proton_crypto::{Secret, key_passphrase};
use proton_rpgp::{DEFAULT_PROFILE, DataEncoding, Signer, Verifier};
use proton_testkit::{ADDRESS_ID, EMAIL, PASSWORD, SALT, approve_sign_in, client, start};

#[tokio::test]
async fn browser_sign_in_hands_over_the_session_and_unlocks_every_key() {
    let fake = start().await;
    let api = client(&fake);
    let sign_in = BrowserLogin::start(&api).await.expect("sign-in starts");
    assert!(
        sign_in
            .url()
            .starts_with("https://account.proton.me/desktop/login?app=drive&pv=3#payload=0%3a"),
        "{}",
        sign_in.url()
    );
    assert!(sign_in.url().ends_with("%3aexternal-drive"));
    assert!(sign_in.poll(&api).await.expect("not yet").is_none());
    assert!(api.session().is_none());

    approve_sign_in(&fake, sign_in.url());
    let passphrases = sign_in
        .wait(&api, Duration::from_millis(10))
        .await
        .expect("approved");
    assert!(api.session().is_some());
    assert_eq!(passphrases.len(), 1);
    let keys = unlock_account(&api, &passphrases)
        .await
        .expect("the key password unlocks the keys");
    assert_eq!(keys.user_keys.len(), 1);
    let address = keys.address(&AddressId::new(ADDRESS_ID)).expect("address");
    assert_eq!(address.email, EMAIL);

    // The unlocked address key signs, and its public half verifies.
    let signature = Signer::new(DEFAULT_PROFILE.clone())
        .with_signing_key(address.primary())
        .sign_detached(b"manifest", DataEncoding::Armored)
        .expect("sign");
    let public = keys
        .own_public_keys(&EMAIL.to_uppercase())
        .expect("own address, any case");
    let verified = Verifier::new(DEFAULT_PROFILE.clone())
        .with_verification_keys(&public)
        .verify_detached(b"manifest", signature, DataEncoding::Armored);
    assert!(verified.is_ok());
}

#[tokio::test]
async fn keys_dont_unlock_with_another_passphrase() {
    let fake = start().await;
    let (api, _) = proton_testkit::signed_in(&fake).await;
    let wrong = KeyPassphrases::same_for(["uk1".to_owned()], &Secret::new(b"wrong".to_vec()));
    let error = unlock_account(&api, &wrong).await.expect_err("locked");
    assert!(matches!(error, AuthError::KeysLocked), "{error}");
}

#[tokio::test]
async fn stored_passphrases_unlock_after_a_restart() {
    let fake = start().await;
    let (api, _) = proton_testkit::signed_in(&fake).await;
    let key = key_passphrase(PASSWORD, SALT).expect("bcrypt");
    let stored = serde_json::to_string(&KeyPassphrases::same_for(["uk1".to_owned()], &key))
        .expect("serializes");
    assert!(!stored.contains(PASSWORD));
    let loaded: KeyPassphrases = serde_json::from_str(&stored).expect("loads");
    unlock_account(&api, &loaded).await.expect("unlocks");
}

#[tokio::test]
async fn the_link_and_its_key_stay_out_of_debug_output() {
    let fake = start().await;
    let api = client(&fake);
    let sign_in = BrowserLogin::start(&api).await.expect("sign-in starts");
    let shown = format!("{sign_in:?}");
    assert!(!shown.contains("payload"), "{shown}");
}
