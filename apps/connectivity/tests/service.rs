//! The service over its real socket. Nothing here reaches Proton: the accounts
//! are made up, and calls fail as they do offline. What Proton answers is
//! tested in `live.rs`.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use account_guard::{Answer, CallKind, EventKind, Reason, Refusal, Sign, State};
use accounts_client::{AccountId, Accounts, App, Failure, Service, SignInState, Typed, Way};
use connectivity::TestService;

const ADDRESS: &str = "someone@example.org";

struct Setup {
    id: AccountId,
    service: TestService,
    folder: tempfile::TempDir,
}

impl Setup {
    async fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let id = TestService::add_account(folder.path(), ADDRESS).await;
        let service = TestService::start(folder.path());
        Self {
            id,
            service,
            folder,
        }
    }

    fn as_app(&self, app: App) -> Accounts {
        Accounts::at(self.service.socket(), app)
    }

    /// Restarts the service with what it stored.
    async fn restart(self) -> Self {
        self.service.stop().await;
        Self {
            service: TestService::start(self.folder.path()),
            ..self
        }
    }
}

async fn state(accounts: &Accounts) -> State {
    accounts.list().await.expect("lists")[0].state
}

#[tokio::test]
async fn an_app_sees_the_account_it_may_use() {
    let setup = Setup::new().await;
    let listed = setup.as_app(App::Drive).list().await.expect("lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, setup.id);
    assert_eq!(listed[0].email, ADDRESS);
    assert_eq!(listed[0].state, State::Active);
}

/// An update may replace the service before the apps, or while they are open.
#[tokio::test]
async fn an_app_from_before_an_update_can_read_an_account() {
    let setup = Setup::new().await;
    let listed = setup.as_app(App::Calendar).list().await.expect("lists");
    let sent = serde_json::to_value(&listed[0]).expect("is JSON");
    assert_eq!(sent["default_for"], serde_json::json!([]));
}

#[tokio::test]
async fn a_block_in_one_app_stops_every_app_until_the_user_resumes() {
    let setup = Setup::new().await;
    let one = setup.as_app(App::Drive).gate(&setup.id);
    let two = setup.as_app(App::Drive).gate(&setup.id);
    let pass = one.enter(CallKind::Call, "a call").await.expect("may call");
    let answer = Answer {
        sign: Sign::Stop(Reason::HumanCheck),
        status: Some(422),
        code: Some(9001),
    };
    pass.finish(answer).await;
    let stopped = Some(Refusal::Paused(Reason::HumanCheck));
    assert_eq!(two.enter(CallKind::Call, "another").await.err(), stopped);

    // It's still stopped after a restart.
    let setup = setup.restart().await;
    let gate = setup.as_app(App::Drive).gate(&setup.id);
    assert_eq!(gate.enter(CallKind::Call, "a call").await.err(), stopped);
    let accounts = setup.as_app(App::Accounts);
    assert!(matches!(
        state(&accounts).await,
        State::Paused {
            reason: Reason::HumanCheck,
            ..
        }
    ));
    let history = accounts.history(&setup.id).await.expect("a history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].kind, EventKind::Paused);
}

#[tokio::test]
async fn an_account_that_can_not_be_checked_stays_paused() {
    let setup = Setup::new().await;
    let accounts = setup.as_app(App::Accounts);
    accounts.pause(&setup.id).await.expect("pauses");
    // Nothing answers the one call that checks it.
    accounts.resume(&setup.id).await.expect_err("no answer");
    assert!(matches!(state(&accounts).await, State::Paused { .. }));
}

#[tokio::test]
async fn an_app_that_dies_in_a_call_gives_its_place_back() {
    let setup = Setup::new().await;
    let gate = setup.as_app(App::Drive).gate(&setup.id);
    let all = async {
        // More dropped calls than may run at once: a leaked place would hang.
        for _ in 0..8 {
            drop(gate.enter(CallKind::Call, "a call").await.expect("enters"));
        }
    };
    tokio::time::timeout(Duration::from_secs(20), all)
        .await
        .expect("there is a place left");
}

#[tokio::test]
async fn an_app_without_access_sees_and_does_nothing() {
    let setup = Setup::new().await;
    let drive_app = setup.as_app(App::Drive);
    // Also what it got before.
    let gate = drive_app.gate(&setup.id);
    let accounts = setup.as_app(App::Accounts);
    accounts
        .set_access(&setup.id, App::Drive, false)
        .await
        .expect("sets");
    assert!(drive_app.list().await.expect("lists").is_empty());
    let refused = drive_app.proton(&setup.id).await;
    assert!(matches!(refused, Err(Failure::NotAllowed)));
    let refused = gate.enter(CallKind::Call, "a call").await.err();
    assert_eq!(refused, Some(Refusal::NotAllowed));
}

#[tokio::test]
async fn signing_out_forgets_everything_and_says_if_proton_was_not_told() {
    let setup = Setup::new().await;
    let accounts = setup.as_app(App::Accounts);
    accounts.pause(&setup.id).await.expect("pauses");
    assert_eq!(accounts.sign_out(&setup.id).await, Ok(false));
    assert!(accounts.list().await.expect("lists").is_empty());
    let secrets = std::fs::read_dir(setup.folder.path().join("secrets")).expect("reads");
    assert_eq!(secrets.count(), 0);
    assert_eq!(accounts.pause(&setup.id).await, Err(Failure::Gone));
}

#[tokio::test]
async fn a_sign_in_without_an_answer_says_why() {
    let setup = Setup::new().await;
    let accounts = setup.as_app(App::Accounts);
    let failure = accounts.begin_sign_in(Service::Proton).await;
    assert!(!failure.expect_err("offline").to_string().is_empty());
}

#[tokio::test]
async fn an_app_without_its_kind_of_sign_in_is_told_which() {
    let folder = tempfile::tempdir().expect("a folder");
    let ways = [Way::ServicePage];
    let id = TestService::add_account_with(folder.path(), ADDRESS, &ways).await;
    let service = TestService::start(folder.path());
    let mail = Accounts::at(service.socket(), App::Mail);
    let listed = &mail.list().await.expect("lists")[0];
    assert!(!listed.is_signed_in_for(App::Mail) && listed.is_signed_in_for(App::Drive));
    let failure = mail.proton(&id).await.err().expect("is refused");
    assert_eq!(failure, Failure::NeedsSignIn(App::Mail, Way::Password));
    assert_eq!(
        failure.to_string(),
        "Mail needs a sign-in with your password. Open Connectivity to do that."
    );
}

/// How a sign-in ends that nothing answers.
async fn end_of(accounts: &Accounts, id: &str) -> SignInState {
    let end = async {
        loop {
            let state = accounts.sign_in_state(id).await.expect("a state");
            if state.is_over() {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let end = tokio::time::timeout(Duration::from_secs(10), end);
    end.await.expect("it is sent only once, so it ends soon")
}

#[tokio::test]
async fn a_password_is_tried_once_and_kept_nowhere() {
    let setup = Setup::new().await;
    let accounts = setup.as_app(App::Accounts);
    let password = "made up, and easy to find";
    let typed = || Typed(password.to_owned());
    assert_eq!(format!("{:?}", typed()), "Typed");

    let begun = accounts
        .sign_in_with_password(Service::Proton, ADDRESS, typed())
        .await;
    let id = begun.expect("begins");
    let end = end_of(&accounts, &id).await;
    assert!(matches!(end, SignInState::Failed(_)), "{end:?}");
    // It waits for nothing, so there is nothing to answer.
    accounts
        .answer_sign_in(&id, typed())
        .await
        .expect_err("is over");
    accounts.cancel_sign_in(&id).await.expect("forgets it");
    assert_eq!(accounts.sign_in_state(&id).await, Err(Failure::Gone));

    let secrets = setup.folder.path().join("secrets");
    for folder in [setup.folder.path(), &secrets] {
        assert!(!all_text(folder).contains(password));
    }
}

#[tokio::test]
async fn a_password_sign_in_needs_an_address_and_a_password() {
    let setup = Setup::new().await;
    let accounts = setup.as_app(App::Accounts);
    for (address, password) in [("", "x"), ("  ", "x"), (ADDRESS, "")] {
        let begun = accounts
            .sign_in_with_password(Service::Proton, address, Typed(password.to_owned()))
            .await;
        assert!(matches!(begun, Err(Failure::Invalid(_))));
    }
}

fn all_text(folder: &Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(folder).expect("reads").flatten() {
        let path = entry.path();
        if path.is_file() {
            text += &String::from_utf8_lossy(&std::fs::read(path).expect("reads"));
        }
    }
    text
}

#[tokio::test]
async fn the_list_of_accounts_holds_no_secret_and_only_the_user_can_read_it() {
    use std::os::unix::fs::PermissionsExt;
    let setup = Setup::new().await;
    let id = setup.id.clone();
    let text = all_text(setup.folder.path());
    assert!(text.contains(&id.0));
    for word in ["token", "session", "passphrase", "made-up"] {
        assert!(!text.to_lowercase().contains(word), "{word} is in {text}");
    }
    for file in [
        setup.folder.path().join("accounts.json"),
        setup.folder.path().join("accounts.sock"),
        setup
            .folder
            .path()
            .join("secrets")
            .join(format!("{id}.json")),
    ] {
        let mode = std::fs::metadata(&file)
            .expect("is there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{} is open to others", file.display());
    }
}

#[tokio::test]
async fn only_accounts_changes_accounts() {
    let setup = Setup::new().await;
    let id = setup.id.clone();
    let drive_app = setup.as_app(App::Drive);
    assert_eq!(drive_app.sign_out(&id).await, Err(Failure::NotAllowed));
    assert_eq!(drive_app.resume(&id).await, Err(Failure::NotAllowed));
    assert_eq!(drive_app.set_name(&id, "x").await, Err(Failure::NotAllowed));
    // The choice that is in every app's settings.
    assert_eq!(drive_app.set_notify(&id, false).await, Ok(()));
    let accounts = setup.as_app(App::Accounts);
    let taken = accounts.set_access(&id, App::Drive, false).await;
    assert_eq!(taken, Ok(()));
    let refused = drive_app.set_notify(&id, true).await;
    assert_eq!(refused, Err(Failure::NotAllowed));
    assert!(drive_app.begin_sign_in(Service::Proton).await.is_err());
    let typed = Typed("x".to_owned());
    let refused = drive_app
        .sign_in_with_password(Service::Proton, ADDRESS, typed.clone())
        .await;
    assert_eq!(refused, Err(Failure::NotAllowed));
    let refused = drive_app.answer_sign_in("x", typed).await;
    assert_eq!(refused, Err(Failure::NotAllowed));
}

#[tokio::test]
async fn settings_are_kept_and_watched() {
    let setup = Setup::new().await;
    let id = setup.id.clone();
    let accounts = setup.as_app(App::Accounts);
    let mut watcher = setup.as_app(App::Drive).watch().await.expect("watches");
    watcher.next().await.expect("the list now");
    accounts
        .set_name(&id, "  Test account ")
        .await
        .expect("names");
    assert_eq!(
        watcher.next().await.expect("a change")[0].name,
        "Test account"
    );
    accounts.set_combined(&id, false).await.expect("sets");
    accounts.set_notify(&id, false).await.expect("sets");
    assert!(accounts.set_name(&id, "   ").await.is_err());
    assert_eq!(
        accounts.set_order(&[]).await,
        Err(Failure::Invalid(
            "The order leaves accounts out.".to_owned()
        ))
    );
    accounts
        .set_order(std::slice::from_ref(&id))
        .await
        .expect("orders");

    let setup = setup.restart().await;
    let after = &setup.as_app(App::Accounts).list().await.expect("lists")[0];
    assert_eq!(after.name, "Test account");
    assert!(!after.in_combined && !after.notify);
}

#[tokio::test]
async fn a_second_service_does_not_take_the_socket() {
    let setup = Setup::new().await;
    let second = connectivity::Server::bind(setup.service.socket()).expect("looks");
    assert!(second.is_none());
    setup
        .as_app(App::Accounts)
        .list()
        .await
        .expect("the first still answers");
}

#[tokio::test]
async fn rubbish_on_the_socket_harms_nothing() {
    use tokio::io::AsyncWriteExt;
    let setup = Setup::new().await;
    for rubbish in [
        &b"\n"[..],
        b"{}\n",
        b"not json\n",
        b"\xff\xfe\n",
        b"{\"app\":",
    ] {
        let mut stream = tokio::net::UnixStream::connect(setup.service.socket())
            .await
            .expect("connects");
        stream.write_all(rubbish).await.expect("writes");
    }
    setup
        .as_app(App::Accounts)
        .list()
        .await
        .expect("still answers");
}

#[tokio::test]
async fn an_unused_service_ends() {
    let folder = tempfile::tempdir().expect("a folder");
    let hub = connectivity::Hub::open(connectivity::Config {
        folder: folder.path().to_owned(),
        secrets: connectivity::Secrets::Files(folder.path().join("secrets")),
        proton: "http://127.0.0.1:9/".to_owned(),
        proton_mail: "http://127.0.0.1:9/".to_owned(),
        sign_in_poll: Duration::from_secs(1),
        notices: false,
    })
    .expect("opens");
    let server = connectivity::Server::bind(&folder.path().join("a.sock"))
        .expect("binds")
        .expect("is free");
    tokio::time::timeout(
        Duration::from_secs(5),
        server.run(Arc::clone(&hub), Some(Duration::from_millis(50))),
    )
    .await
    .expect("ends by itself")
    .expect("without an error");
}

#[tokio::test]
async fn a_damaged_list_is_not_overwritten() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("accounts.json");
    std::fs::write(&file, "{ broken").expect("writes");
    let opened = connectivity::Hub::open(connectivity::Config {
        folder: folder.path().to_owned(),
        secrets: connectivity::Secrets::Files(folder.path().join("secrets")),
        proton: "http://127.0.0.1:9/".to_owned(),
        proton_mail: "http://127.0.0.1:9/".to_owned(),
        sign_in_poll: Duration::from_secs(1),
        notices: false,
    });
    assert!(opened.is_err());
    assert_eq!(std::fs::read_to_string(file).expect("reads"), "{ broken");
}
