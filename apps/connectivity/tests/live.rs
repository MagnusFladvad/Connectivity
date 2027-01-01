//! Connectivity against the real Proton, on the test account (`docs/testing.md`).
//! Proton is never made to refuse a call: that could get the account blocked.

use std::time::Duration;

use account_guard::{Reason, Refusal, State};
use accounts_client::{AccountInfo, App, Failure, Service, SignInState};
use app_testkit::{Page, Scheme, Site};
use proton_testkit::TestAccount;
use tokio::process::Command;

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
#[ignore = "calls Proton, on the test account signed in with the password"]
async fn every_app_gets_a_session_that_may_read_what_it_shows() {
    // What each app starts with. One sign-in with the password covers them
    // all; Drive gets a smaller session, which Proton refuses the others.
    let calls = [
        (App::Mail, "mail/v4/messages/count"),
        (App::Calendar, "calendar/v1/user-settings"),
        (App::Drive, "drive/volumes"),
    ];
    for (app, path) in calls {
        let account = TestAccount::find(app).await;
        assert!(account.info.is_signed_in_for(app));
        let (api, keys) = account.proton().await;
        assert!(!keys.user_keys.is_empty());
        api.read_raw(path).await.expect("answers");
        let old = api.session().expect("a session");
        assert_eq!(old.refresh_token, "", "only the service holds it");
        let new = api.renewed_session(&old.access_token).await;
        let new = new.expect("renews");
        assert!(new.access_token != old.access_token, "the session is new");
        api.read_raw(path).await.expect("the new session works");
    }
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

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_profile_is_read_again() {
    let account = TestAccount::find(App::Accounts).await;
    let id = &account.info.id;
    account.accounts.refresh(id).await.expect("Proton answers");
    let now = TestAccount::find(App::Accounts).await;
    assert!(now.info.profile.max_space > 0);
}

#[tokio::test]
#[ignore = "calls Proton"]
async fn a_sign_in_waits_for_approval_and_can_be_given_up() {
    let account = TestAccount::find(App::Accounts).await;
    let accounts = &account.accounts;
    let sign_in = accounts.begin_sign_in(Service::Proton).await;
    let sign_in = sign_in.expect("Proton gives a page");
    // The link holds a key: no message shows it.
    assert!(
        sign_in
            .url
            .starts_with("https://account.proton.me/desktop/login?"),
        "it is Proton's own page"
    );
    assert!(!sign_in.code.is_empty());
    // Long enough for Proton to be asked, and to say "not yet".
    tokio::time::sleep(Duration::from_secs(8)).await;
    let state = accounts.sign_in_state(&sign_in.id).await;
    assert!(matches!(state, Ok(SignInState::Waiting)));
    accounts.cancel_sign_in(&sign_in.id).await.expect("ends");
    let state = accounts.sign_in_state(&sign_in.id).await;
    assert!(matches!(state, Err(Failure::Gone)));
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_pauses_checks_and_resumes() {
    let account = TestAccount::find(App::Accounts).await;
    let id = account.info.id.0.clone();
    let run = async |command: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_connectivity"))
            .args([command, &id])
            .output()
            .await
            .expect("runs");
        assert!(output.status.success(), "{command} failed");
        String::from_utf8(output.stdout).expect("text")
    };
    run("pause").await;
    let resumed = run("resume").await;
    assert!(resumed.contains("works again"));
    let history = run("history").await;
    let last = history.trim_end().lines().last().expect("a history");
    assert!(last.contains("HTTP 200, code 1000"), "{last}");
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_page_pauses_checks_and_resumes() {
    let account = TestAccount::find(App::Accounts).await;
    let folder = tempfile::tempdir().expect("a folder");
    let site = Site::start(
        Command::new(env!("CARGO_BIN_EXE_connectivity"))
            .args(["web", "--address", "127.0.0.1:0"])
            .env("XDG_DATA_HOME", folder.path()),
    )
    .await;
    let page = Page::open(site.link(), Scheme::Light).await;
    page.click("button", &at_the_side(&account.info)).await;
    page.see("heading", &account.info.name).await;
    page.click("button", "Refresh").await;
    page.click("button", "Pause").await;
    page.see("heading", "This account is paused").await;
    page.click("button", "Resume").await;
    page.click("checkbox", "I have checked the account in the browser")
        .await;
    page.click("button", "Resume").await;
    page.gone("heading", "This account is paused").await;
    page.see("button", "Pause").await;
    assert!(!page.has("heading", "That did not work").await);
}

/// What a screen reader calls the account at the side.
fn at_the_side(account: &AccountInfo) -> String {
    format!("{} {}", account.name, account.subtitle())
}
