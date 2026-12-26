//! Whether one sign-in with the password is enough for every app: Drive gets a
//! session of its own from it, which may do less.
//!
//! It uses the session that Accounts gives to Mail, and ends only the one that
//! it makes.

mod common;

use std::sync::Arc;

use accounts_client::App;
use proton_api::{ApiClient, ApiClientConfig, ApiError, PROTON};
use proton_auth::{AuthError, session_for_drive};
use proton_drive::Drive;
use proton_testkit::TestAccount;

use common::StopsAtOnce;

/// An error without what may be private in it.
fn told(error: &ApiError) -> String {
    match error {
        ApiError::Api { status, code, .. } => format!("refused, status {status}, code {code}"),
        ApiError::Http { status } => format!("status {status}"),
        _ => "no usable answer".to_owned(),
    }
}

/// What Drive's session may do. Returns what is not as expected.
async fn tried(drive: &Arc<ApiClient>, account: &TestAccount) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut say = |right: bool, what: &str| {
        println!("ANSWER {what}: {right}");
        if !right {
            wrong.push(what.to_owned());
        }
    };
    let (parent, keys) = account.proton().await;
    match Drive::open(Arc::clone(drive), &keys, "connectivity-test").await {
        Ok(_) => say(true, "Drive opens"),
        Err(_) => say(false, "Drive opens"),
    }
    let old = drive.session().expect("a session").access_token.clone();
    let renewed = drive.renewed_session(&old).await;
    say(renewed.is_ok(), "its session is renewed");
    for path in ["mail/v4/messages/count", "calendar/v1/user-settings"] {
        let may = drive.read_raw(path).await;
        if let Err(error) = &may {
            println!("ANSWER {path}: {}", told(error));
        }
        say(may.is_err(), &format!("Drive may not read {path}"));
    }
    say(parent.user().await.is_ok(), "the first session goes on");
    wrong
}

#[tokio::test]
#[ignore = "calls Proton, on the test account signed in with the password"]
async fn drive_gets_a_narrower_session_of_its_own() {
    let account = TestAccount::find(App::Mail).await;
    let (with_password, _) = account.proton().await;
    let gate = Arc::new(StopsAtOnce::default());
    let config = ApiClientConfig::new(PROTON);
    let drive = Arc::new(ApiClient::new(config, gate).expect("a client"));
    if let Err(error) = session_for_drive(&with_password, &drive).await {
        match &error {
            AuthError::Api(error) => panic!("no session: {}", told(error)),
            _ => panic!("no session"),
        }
    }
    let wrong = tried(&drive, &account).await;
    let ended = drive.logout().await.is_ok();
    println!("ANSWER the new session ends: {ended}");
    let goes_on = with_password.user().await.is_ok();
    println!("ANSWER the first session goes on without it: {goes_on}");
    assert!(ended && goes_on && wrong.is_empty(), "wrong: {wrong:?}");
}
