//! Accounts against the real Proton, on the test account (`docs/testing.md`).
//! Proton is never made to refuse a call: that could get the account blocked.

use account_guard::{Reason, Refusal, State};
use accounts_client::{App, Failure};
use proton_testkit::TestAccount;

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_app_gets_the_account_but_never_its_refresh_token() {
    let account = TestAccount::find(App::Drive).await;
    let (api, keys) = account.proton().await;
    assert!(!keys.user_keys.is_empty());
    assert_eq!(api.session().expect("a session").refresh_token, "");
    let user = api.user().await.expect("answers");
    assert!(user.max_space > 0);
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn two_apps_that_need_a_new_session_get_the_same_one() {
    let account = TestAccount::find(App::Drive).await;
    let one = account.proton().await.0;
    let two = account.proton().await.0;
    let old = one.session().expect("a session").access_token.clone();
    let (first, second) = tokio::join!(one.renewed_session(&old), two.renewed_session(&old));
    let first = first.expect("renews").access_token.clone();
    let second = second.expect("renews").access_token.clone();
    assert!(first != old, "the session is new");
    assert!(first == second, "both apps have the same session");
    one.user().await.expect("the new session works");
    two.user().await.expect("in both");
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_paused_account_stops_and_one_check_resumes_it() {
    let account = TestAccount::find(App::Accounts).await;
    let id = &account.info.id;
    let (api, _) = account.proton().await;
    account.accounts.pause(id).await.expect("pauses");
    let refused = api.user().await.expect_err("nothing is sent");
    let opened = account.accounts.proton(id).await.err();
    // Resumed before anything is checked, so that a failed test leaves the
    // account usable.
    account.accounts.resume(id).await.expect("Proton answers");
    assert!(matches!(
        refused,
        proton_api::ApiError::Stopped(Refusal::Paused(Reason::ByUser))
    ));
    assert_eq!(
        opened,
        Some(Failure::Stopped(Refusal::Paused(Reason::ByUser)))
    );
    let now = TestAccount::find(App::Accounts).await;
    assert_eq!(now.info.state, State::Active);
    api.user().await.expect("goes on");
}
