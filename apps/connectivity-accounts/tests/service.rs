//! The service over its real socket, against the fake Proton with real keys.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use account_guard::{EventKind, Reason, Refusal, State};
use accounts_client::{AccountId, Accounts, App, Failure, Service, SignInState};
use connectivity_accounts::TestService;
use proton_api::ApiError;
use proton_drive::Drive;
use proton_fake::{FakeProton, Fault};
use proton_testkit::approve_sign_in;

struct Setup {
    fake: FakeProton,
    service: TestService,
    folder: tempfile::TempDir,
}

impl Setup {
    async fn new() -> Self {
        let fake = proton_testkit::start().await;
        let folder = tempfile::tempdir().expect("a folder");
        let service = TestService::start(fake.base_url(), folder.path());
        Self {
            fake,
            service,
            folder,
        }
    }

    fn as_app(&self, app: App) -> Accounts {
        Accounts::at(self.service.socket(), app)
    }

    /// Restarts the service with what it stored.
    async fn restart(&mut self) {
        let old = std::mem::replace(
            &mut self.service,
            TestService::start(self.fake.base_url(), &self.folder.path().join("unused")),
        );
        old.stop().await;
        self.service = TestService::start(self.fake.base_url(), self.folder.path());
    }

    async fn sign_in(&self) -> AccountId {
        let accounts = self.as_app(App::Accounts);
        let sign_in = accounts
            .begin_sign_in(Service::Proton)
            .await
            .expect("begins");
        approve_sign_in(&self.fake, &sign_in.url);
        match finished(&accounts, &sign_in.id).await {
            SignInState::Done(id) => id,
            other => panic!("the sign-in ended as {other:?}"),
        }
    }
}

/// Waits until a sign-in is over.
async fn finished(accounts: &Accounts, id: &str) -> SignInState {
    for _ in 0..500 {
        let state = accounts
            .sign_in_state(id)
            .await
            .expect("the sign-in is known");
        if state != SignInState::Waiting {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the sign-in never ended");
}

async fn state(accounts: &Accounts) -> State {
    accounts.list().await.expect("lists")[0].state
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
async fn a_sign_in_adds_an_account_that_drive_can_use() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;

    let drive_app = setup.as_app(App::Drive);
    let listed = drive_app.list().await.expect("lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, id);
    assert_eq!(listed[0].email, proton_testkit::EMAIL);
    assert_eq!(listed[0].state, State::Active);
    assert!(listed[0].is_default(App::Drive));

    let (api, keys) = drive_app.proton(&id).await.expect("a client");
    let drive = Drive::open(api, &keys, "test").await.expect("opens");
    let root = drive.root().link_id.clone();
    drive
        .create_folder(&root, "From Drive")
        .await
        .expect("makes");
    assert_eq!(
        drive.list_folder(&root).await.expect("lists").nodes.len(),
        1
    );
}

#[tokio::test]
async fn the_list_of_accounts_holds_no_secret_and_only_the_user_can_read_it() {
    use std::os::unix::fs::PermissionsExt;
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let text = all_text(setup.folder.path());
    assert!(text.contains(&id.0));
    for word in ["token", "session", "passphrase"] {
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
async fn apps_never_get_the_refresh_token() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let (api, _) = setup
        .as_app(App::Drive)
        .proton(&id)
        .await
        .expect("a client");
    assert_eq!(api.session().expect("a session").refresh_token, "");
}

#[tokio::test]
async fn several_apps_with_an_expired_session_cost_one_renewal() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let one = setup.as_app(App::Drive).proton(&id).await.expect("one").0;
    let two = setup.as_app(App::Drive).proton(&id).await.expect("two").0;
    setup.fake.expire_access_tokens();
    setup.fake.clear_requests();
    let (first, second) = tokio::join!(one.user(), two.user());
    first.expect("goes on");
    second.expect("goes on");
    assert_eq!(setup.fake.requests_to("auth/v4/refresh").len(), 1);
}

#[tokio::test]
async fn the_renewed_session_survives_a_restart() {
    let mut setup = Setup::new().await;
    let id = setup.sign_in().await;
    let (api, _) = setup
        .as_app(App::Drive)
        .proton(&id)
        .await
        .expect("a client");
    setup.fake.expire_access_tokens();
    api.user().await.expect("renews");
    setup.restart().await;
    let (api, _) = setup
        .as_app(App::Drive)
        .proton(&id)
        .await
        .expect("a client");
    api.user().await.expect("still signed in");
}

#[tokio::test]
async fn a_block_in_one_app_stops_every_app_until_the_user_resumes() {
    let mut setup = Setup::new().await;
    let id = setup.sign_in().await;
    let one = setup.as_app(App::Drive).proton(&id).await.expect("one").0;
    let two = setup.as_app(App::Drive).proton(&id).await.expect("two").0;
    setup.fake.inject(Fault::ApiError {
        path: "core/v4/users".to_owned(),
        status: 422,
        code: 9001,
    });
    let _ = one.user().await.expect_err("Proton wants to see a person");
    setup.fake.clear_requests();
    let refused = two.user().await.expect_err("the other app is stopped too");
    assert!(
        matches!(
            refused,
            ApiError::Stopped(Refusal::Paused(Reason::HumanCheck))
        ),
        "{refused}"
    );
    assert!(setup.fake.requests().is_empty(), "nothing was sent");

    // It's still stopped after a restart.
    setup.restart().await;
    let accounts = setup.as_app(App::Accounts);
    assert!(matches!(state(&accounts).await, State::Paused { .. }));
    let refused = setup.as_app(App::Drive).proton(&id).await;
    assert!(matches!(refused, Err(Failure::Stopped(Refusal::Paused(_)))));

    accounts.resume(&id).await.expect("the check goes through");
    assert_eq!(state(&accounts).await, State::Active);
    assert_eq!(
        setup.fake.requests().len(),
        1,
        "one call checks the account"
    );
    let kinds: Vec<EventKind> = accounts
        .history(&id)
        .await
        .expect("a history")
        .into_iter()
        .map(|event| event.kind)
        .collect();
    assert_eq!(kinds, [EventKind::Paused, EventKind::Resumed]);
}

#[tokio::test]
async fn a_failed_check_keeps_the_account_paused() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let accounts = setup.as_app(App::Accounts);
    accounts.pause(&id).await.expect("pauses");
    setup.fake.inject(Fault::ApiError {
        path: "core/v4/users".to_owned(),
        status: 422,
        code: 9001,
    });
    accounts.resume(&id).await.expect_err("still blocked");
    assert!(matches!(
        state(&accounts).await,
        State::Paused {
            reason: Reason::HumanCheck,
            ..
        }
    ));
}

#[tokio::test]
async fn an_app_that_dies_in_a_call_gives_its_place_back() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let (api, _) = setup
        .as_app(App::Drive)
        .proton(&id)
        .await
        .expect("a client");
    // More dropped calls than may run at once: a leaked place would hang here.
    for _ in 0..8 {
        setup.fake.inject(Fault::Delay {
            path: "core/v4/users".to_owned(),
            millis: 200,
        });
        let _ = tokio::time::timeout(Duration::from_millis(60), api.user()).await;
    }
    tokio::time::timeout(Duration::from_secs(20), api.user())
        .await
        .expect("there is a place left")
        .expect("goes through");
}

#[tokio::test]
async fn an_app_without_access_sees_and_does_nothing() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let drive_app = setup.as_app(App::Drive);
    let (api, _) = drive_app.proton(&id).await.expect("a client");
    let accounts = setup.as_app(App::Accounts);
    accounts
        .set_access(&id, App::Drive, false)
        .await
        .expect("sets");

    assert!(drive_app.list().await.expect("lists").is_empty());
    let refused = drive_app.proton(&id).await;
    assert!(matches!(refused, Err(Failure::NotAllowed)));
    // Also a client it got before.
    let refused = api.user().await.expect_err("refused");
    assert!(matches!(refused, ApiError::Stopped(Refusal::NotAllowed)));
}

#[tokio::test]
async fn only_accounts_changes_accounts() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let drive_app = setup.as_app(App::Drive);
    assert_eq!(drive_app.sign_out(&id).await, Err(Failure::NotAllowed));
    assert_eq!(drive_app.resume(&id).await, Err(Failure::NotAllowed));
    assert_eq!(drive_app.set_name(&id, "x").await, Err(Failure::NotAllowed));
    assert!(drive_app.begin_sign_in(Service::Proton).await.is_err());
}

#[tokio::test]
async fn settings_are_kept_and_watched() {
    let mut setup = Setup::new().await;
    let id = setup.sign_in().await;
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
    accounts.set_default(App::Drive, &id).await.expect("sets");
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

    setup.restart().await;
    let after = &setup.as_app(App::Accounts).list().await.expect("lists")[0];
    assert_eq!(after.name, "Test account");
    assert!(!after.in_combined && !after.notify);
}

#[tokio::test]
async fn signing_in_again_does_not_add_the_account_twice() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let accounts = setup.as_app(App::Accounts);
    accounts.set_name(&id, "Mine").await.expect("names");
    // Proton ends the session: the account asks for a new sign-in.
    setup.fake.revoke_sessions();
    accounts
        .refresh(&id)
        .await
        .expect_err("the session is over");
    assert_eq!(state(&accounts).await, State::SignIn);

    assert_eq!(setup.sign_in().await, id);
    let listed = accounts.list().await.expect("lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Mine");
    assert_eq!(listed[0].state, State::Active);
    accounts.refresh(&id).await.expect("the new session works");
}

#[tokio::test]
async fn signing_out_ends_the_session_and_forgets_everything() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let accounts = setup.as_app(App::Accounts);
    assert_eq!(accounts.sign_out(&id).await, Ok(true));
    assert!(accounts.list().await.expect("lists").is_empty());
    let ended = setup
        .fake
        .requests()
        .iter()
        .any(|r| r.method == "DELETE" && r.path == "auth/v4");
    assert!(ended, "Proton was told");
    let secrets = std::fs::read_dir(setup.folder.path().join("secrets")).expect("reads");
    assert_eq!(secrets.count(), 0);
    assert_eq!(accounts.pause(&id).await, Err(Failure::Gone));
}

#[tokio::test]
async fn signing_out_of_a_paused_account_sends_nothing_and_says_so() {
    let setup = Setup::new().await;
    let id = setup.sign_in().await;
    let accounts = setup.as_app(App::Accounts);
    accounts.pause(&id).await.expect("pauses");
    setup.fake.clear_requests();
    assert_eq!(accounts.sign_out(&id).await, Ok(false));
    assert!(setup.fake.requests().is_empty());
}

#[tokio::test]
async fn a_cancelled_sign_in_is_not_asked_about_again() {
    let setup = Setup::new().await;
    let accounts = setup.as_app(App::Accounts);
    let sign_in = accounts
        .begin_sign_in(Service::Proton)
        .await
        .expect("begins");
    accounts.cancel_sign_in(&sign_in.id).await.expect("cancels");
    tokio::time::sleep(Duration::from_millis(50)).await;
    setup.fake.clear_requests();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(setup.fake.requests().is_empty());
    assert_eq!(
        accounts.sign_in_state(&sign_in.id).await,
        Err(Failure::Gone)
    );
}

#[tokio::test]
async fn a_refused_sign_in_says_why() {
    let setup = Setup::new().await;
    let accounts = setup.as_app(App::Accounts);
    setup.fake.inject(Fault::ApiError {
        path: "sessions/forks".to_owned(),
        status: 422,
        code: 9001,
    });
    let failure = accounts
        .begin_sign_in(Service::Proton)
        .await
        .expect_err("refused");
    assert!(!failure.to_string().is_empty());
    // The user may try again at once.
    accounts
        .begin_sign_in(Service::Proton)
        .await
        .expect("begins");
}

#[tokio::test]
async fn a_second_service_does_not_take_the_socket() {
    let setup = Setup::new().await;
    let second = connectivity_accounts::Server::bind(setup.service.socket()).expect("looks");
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
    let hub = connectivity_accounts::Hub::open(connectivity_accounts::Config {
        folder: folder.path().to_owned(),
        secrets: connectivity_accounts::Secrets::Files(folder.path().join("secrets")),
        proton: "http://127.0.0.1:9/".to_owned(),
        sign_in_poll: Duration::from_secs(1),
        notices: false,
    })
    .expect("opens");
    let server = connectivity_accounts::Server::bind(&folder.path().join("a.sock"))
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
    let opened = connectivity_accounts::Hub::open(connectivity_accounts::Config {
        folder: folder.path().to_owned(),
        secrets: connectivity_accounts::Secrets::Files(folder.path().join("secrets")),
        proton: "http://127.0.0.1:9/".to_owned(),
        sign_in_poll: Duration::from_secs(1),
        notices: false,
    });
    assert!(opened.is_err());
    assert_eq!(std::fs::read_to_string(file).expect("reads"), "{ broken");
}
