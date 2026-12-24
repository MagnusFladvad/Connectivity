//! Every `proton-api` call against the fake Proton server: what it sends, what it
//! parses, and how the transport behaves (refresh, 429, 5xx, timeouts).

use std::sync::Arc;
use std::time::{Duration, Instant};

use account_guard::{
    CallKind, Gate, Guard, Keeper, KeptGate, Limits, OpenGate, Reason, Refusal, Saved, State,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bytes::Bytes;
use proton_api::{
    ApiClient, ApiClientConfig, ApiError, BlockUploadRequest, CommitRevision, CreateFileDraft,
    CreateFolder, EventType, FileDraft, LinkId, LinkType, MoveItem, MoveMultiple, NewSmallFile,
    NewSmallRevision, RenameLink, Session, TRASH_BATCH, UploadedBlock, VolumeId,
};
use proton_fake::{Account, FakeProton, Fault, LinkSeed};
use serde_json::json;
use sha2::{Digest, Sha256};

const ME: &str = "tester@proton.me";
const CLIENT_UID: &str = "connectivity-test";

/// A 64-character lowercase hex name hash.
fn hash(n: u32) -> String {
    format!("{n:064x}")
}

fn config(fake: &FakeProton) -> ApiClientConfig {
    ApiClientConfig::new(fake.base_url())
}

fn client(fake: &FakeProton) -> ApiClient {
    ApiClient::new(config(fake), Arc::new(OpenGate)).expect("client builds")
}

/// A client with a session already in place.
async fn logged_in() -> (FakeProton, ApiClient) {
    let fake = FakeProton::start().await;
    let api = client(&fake);
    let (uid, access_token, refresh_token) = fake.create_session();
    api.set_session(Some(Session {
        uid,
        access_token,
        refresh_token,
    }));
    (fake, api)
}

fn volume(fake: &FakeProton) -> VolumeId {
    VolumeId::new(fake.volume_id())
}

fn root(fake: &FakeProton) -> LinkId {
    LinkId::new(fake.root_id())
}

fn folder_body(parent: &LinkId, n: u32) -> CreateFolder {
    CreateFolder {
        parent_link_id: parent.clone(),
        name: format!("encrypted-name-{n}"),
        hash: hash(n),
        node_key: "node-key".to_owned(),
        node_passphrase: "node-passphrase".to_owned(),
        node_passphrase_signature: "node-passphrase-signature".to_owned(),
        node_hash_key: "node-hash-key".to_owned(),
        signature_address: ME.to_owned(),
        xattr: None,
    }
}

/// A content key packet long enough to carry a 32-byte verification code.
fn content_key_packet() -> String {
    BASE64.encode((0u8..64).collect::<Vec<u8>>())
}

fn token_for(code: &[u8], block: &[u8]) -> Vec<u8> {
    code.iter()
        .enumerate()
        .map(|(i, c)| c ^ block.get(i).copied().unwrap_or(0))
        .collect()
}

// --- Login and session ---------------------------------------------------

#[tokio::test]
async fn browser_sign_in_waits_for_approval_then_hands_over_the_session() {
    let fake = FakeProton::start().await;
    let api = client(&fake);
    let fork = api.session_fork_init().await.expect("fork starts");
    assert_ne!(fork.selector, "");
    assert_ne!(fork.user_code, "");
    let init = &fake.requests_to("auth/v4/sessions/forks")[0];
    assert_eq!(init.method, "GET");
    assert!(!init.bearer, "a sign-in starts without a session");
    let waiting = api
        .session_fork_status(&fork.selector)
        .await
        .expect("422 means not yet");
    assert!(waiting.is_none());
    assert!(fake.approve_fork(&fork.user_code, &[7u8; 32], "key password"));
    let forked = api
        .session_fork_status(&fork.selector)
        .await
        .expect("approved")
        .expect("session handed over");
    assert_ne!(forked.uid, "");
    assert!(forked.refresh_token.is_some());
    assert_ne!(forked.payload, "");
    api.set_session(Some(Session {
        uid: forked.uid,
        access_token: forked.access_token,
        refresh_token: forked.refresh_token.expect("refresh token"),
    }));
    api.user().await.expect("the forked session works");
}

#[tokio::test]
async fn expired_access_token_is_refreshed_once_and_stored() {
    let (fake, api) = logged_in().await;
    let updates = api.subscribe_session();
    let before = api.session().expect("session");
    fake.expire_access_tokens();
    api.my_files().await.expect("call succeeds after refresh");
    let after = api.session().expect("still logged in");
    assert_ne!(before.access_token, after.access_token);
    assert_ne!(
        before.refresh_token, after.refresh_token,
        "refresh tokens rotate"
    );
    assert!(
        updates.has_changed().expect("sender alive"),
        "subscribers hear about it"
    );
    let refresh = &fake.requests_to("auth/v4/refresh")[0];
    assert!(refresh.bearer, "the expired access token goes along");
    assert_eq!(refresh.uid.as_deref(), Some(before.uid.as_str()));
    let body = refresh.json.as_ref().expect("JSON body");
    assert_eq!(body["GrantType"], "refresh_token");
    assert_eq!(body["ResponseType"], "token");
    assert_eq!(body["RefreshToken"], before.refresh_token.as_str());
    assert_eq!(body["RedirectURI"], "https://proton.me");
    assert!(body.get("UID").is_none(), "UID in the body is deprecated");
}

/// Notes the session it is asked to keep, and which one the client held then.
struct Recorder {
    api: std::sync::Mutex<Option<Arc<ApiClient>>>,
    kept: std::sync::Mutex<Vec<(Session, Option<Session>)>>,
}

impl proton_api::SessionSaver for Recorder {
    fn save<'a>(
        &'a self,
        session: &'a Session,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let held = self
                .api
                .lock()
                .expect("lock")
                .as_ref()
                .and_then(|api| api.session());
            self.kept
                .lock()
                .expect("lock")
                .push((session.clone(), held));
            Ok(())
        })
    }
}

#[tokio::test]
async fn a_refreshed_session_is_kept_before_it_is_used() {
    let (fake, api) = logged_in().await;
    let api = Arc::new(api);
    let recorder = Arc::new(Recorder {
        api: std::sync::Mutex::new(Some(Arc::clone(&api))),
        kept: std::sync::Mutex::new(Vec::new()),
    });
    api.set_session_saver(Arc::clone(&recorder) as _);
    let before = api.session().expect("session");
    fake.expire_access_tokens();
    api.my_files().await.expect("call succeeds after refresh");
    let kept = recorder.kept.lock().expect("lock");
    assert_eq!(kept.len(), 1, "kept once");
    let (saved, held_then) = &kept[0];
    assert_ne!(saved.refresh_token, before.refresh_token, "the new tokens");
    assert_eq!(
        held_then.as_ref().map(|s| s.access_token.as_str()),
        Some(before.access_token.as_str()),
        "the client still had the old session while they were kept"
    );
    assert_eq!(
        api.session().map(|s| s.refresh_token.clone()),
        Some(saved.refresh_token.clone()),
        "and uses them after"
    );
    // Break the reference cycle the test made.
    *recorder.api.lock().expect("lock") = None;
}

#[tokio::test]
async fn dead_session_means_login_required() {
    let (fake, api) = logged_in().await;
    fake.revoke_sessions();
    let error = api.my_files().await.expect_err("session is dead");
    assert!(matches!(error, ApiError::LoginRequired), "{error}");
    assert!(api.session().is_none());
}

#[tokio::test]
async fn a_refresh_that_fails_for_another_reason_keeps_the_session() {
    let (fake, api) = logged_in().await;
    fake.expire_access_tokens();
    fake.inject(Fault::ApiError {
        path: "auth/v4/refresh".to_owned(),
        status: 403,
        code: 9999,
    });
    let error = api.my_files().await.expect_err("the refresh failed");
    assert!(!matches!(error, ApiError::LoginRequired), "{error}");
    assert!(api.session().is_some(), "not logged out for a 403");
    api.my_files().await.expect("the next refresh works");
}

#[tokio::test]
async fn logout_ends_the_session() {
    let (fake, api) = logged_in().await;
    api.logout().await.expect("logout");
    assert!(api.session().is_none());
    assert_eq!(fake.requests_to("auth/v4")[0].method, "DELETE");
}

// --- Transport ------------------------------------------------------------

#[tokio::test]
async fn every_request_identifies_the_app_honestly() {
    let (fake, api) = logged_in().await;
    api.my_files().await.expect("my files");
    for request in fake.requests() {
        let version = request.app_version.expect("x-pm-appversion is sent");
        assert!(
            version.starts_with("external-drive-connectivity@"),
            "{version}"
        );
    }
}

#[tokio::test]
async fn a_wrong_app_version_is_rejected_by_proton() {
    let fake = FakeProton::start().await;
    let api = ApiClient::new(
        ApiClientConfig {
            app_version: "Connectivity".to_owned(),
            ..config(&fake)
        },
        Arc::new(OpenGate),
    )
    .expect("client");
    let error = api.session_fork_init().await.expect_err("rejected");
    assert_eq!(error.code(), Some(5001));
}

/// A client behind the real guard, signed in.
async fn guarded() -> (FakeProton, ApiClient, Arc<Keeper>) {
    let fake = FakeProton::start().await;
    let guard = Guard::new(Limits::PROTON, Saved::default());
    let keeper = Keeper::new(guard, Box::new(|_, _| {}));
    let gate = Arc::new(KeptGate(Arc::clone(&keeper)));
    let api = ApiClient::new(config(&fake), gate).expect("client");
    let (uid, access_token, refresh_token) = fake.create_session();
    api.set_session(Some(Session {
        uid,
        access_token,
        refresh_token,
    }));
    (fake, api, keeper)
}

#[tokio::test]
async fn rate_limit_waits_for_retry_after_then_retries() {
    let (fake, api, _) = guarded().await;
    fake.inject(Fault::RateLimit {
        path: "my-files".to_owned(),
        retry_after: Some(1),
    });
    let started = Instant::now();
    api.my_files().await.expect("succeeds after waiting");
    assert!(
        started.elapsed() >= Duration::from_secs(1),
        "waited for Retry-After"
    );
    assert_eq!(fake.requests_to("my-files").len(), 2);
}

#[tokio::test]
async fn a_long_retry_after_fails_at_once_and_nothing_is_sent_meanwhile() {
    let (fake, api, _) = guarded().await;
    fake.inject(Fault::RateLimit {
        path: "my-files".to_owned(),
        retry_after: Some(600),
    });
    let error = api.my_files().await.expect_err("too long to wait inside");
    assert!(
        matches!(error, ApiError::Stopped(Refusal::Waiting(600..))),
        "{error}"
    );
    let _ = api.user().await.expect_err("nothing goes through");
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test]
async fn a_warning_sign_stops_every_later_call() {
    let (fake, api, keeper) = guarded().await;
    fake.inject(Fault::ApiError {
        path: "my-files".to_owned(),
        status: 422,
        code: 9001,
    });
    let error = api.my_files().await.expect_err("refused");
    assert_eq!(error.code(), Some(9001), "{error}");
    let error = api.user().await.expect_err("stopped");
    assert!(
        matches!(
            error,
            ApiError::Stopped(Refusal::Paused(Reason::HumanCheck))
        ),
        "{error}"
    );
    assert_eq!(fake.requests().len(), 1, "nothing more was sent");

    // The user resumes: one small read, then everything.
    assert!(keeper.begin_resume());
    let _ = api.user().await.expect_err("only the check may go");
    api.check().await.expect("Proton answers again");
    api.my_files().await.expect("active again");
    assert_eq!(keeper.read(|guard, _| guard.state()), State::Active);
}

#[tokio::test]
async fn a_dead_session_asks_for_a_sign_in_and_is_not_tried_again() {
    let (fake, api, keeper) = guarded().await;
    fake.revoke_sessions();
    let error = api.my_files().await.expect_err("dead");
    assert!(matches!(error, ApiError::LoginRequired), "{error}");
    assert_eq!(keeper.read(|guard, _| guard.state()), State::SignIn);
    assert_eq!(fake.requests_to("refresh").len(), 1, "renewed once");
}

#[tokio::test]
async fn a_call_given_up_frees_its_place() {
    let (fake, api, keeper) = guarded().await;
    for _ in 0..4 {
        fake.inject(Fault::Delay {
            path: "my-files".to_owned(),
            millis: 5000,
        });
    }
    for _ in 0..4 {
        let call = tokio::time::timeout(Duration::from_millis(50), api.my_files());
        assert!(call.await.is_err(), "given up");
    }
    let gate = KeptGate(keeper);
    let entered = tokio::time::timeout(Duration::from_secs(2), gate.enter(CallKind::Call, "x"));
    assert!(entered.await.expect("a place is free").is_ok());
}

/// Hands out a session prepared by the test.
struct Lender(Session);

impl proton_api::Renewer for Lender {
    fn renew<'a>(
        &'a self,
        _failed: &'a Session,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Session, ApiError>> + Send + 'a>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

#[tokio::test]
async fn an_app_gets_a_renewed_session_from_elsewhere() {
    let (fake, api) = logged_in().await;
    let (uid, access_token, _) = fake.create_session();
    api.set_renewer(Arc::new(Lender(Session {
        uid: uid.clone(),
        access_token,
        refresh_token: String::new(),
    })));
    api.set_session(Some(Session {
        uid: "old".to_owned(),
        access_token: "old".to_owned(),
        refresh_token: String::new(),
    }));
    api.my_files().await.expect("works with the lent session");
    assert_eq!(api.session().expect("session").uid, uid);
    assert!(
        fake.requests_to("refresh").is_empty(),
        "never renews itself"
    );
}

#[tokio::test]
async fn a_server_error_is_retried_once() {
    let (fake, api) = logged_in().await;
    fake.inject(Fault::ServerError {
        path: "my-files".to_owned(),
    });
    api.my_files().await.expect("second try works");
    fake.inject(Fault::ServerError {
        path: "my-files".to_owned(),
    });
    fake.inject(Fault::ServerError {
        path: "my-files".to_owned(),
    });
    let error = api.my_files().await.expect_err("two in a row fail");
    assert!(matches!(error, ApiError::Http { status: 500 }), "{error}");
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let (fake, api) = logged_in().await;
    // Wherever it points, the session's headers must not go there.
    fake.inject(Fault::Redirect {
        path: "my-files".to_owned(),
        location: format!("{}core/v4/addresses", fake.base_url()),
    });
    fake.clear_requests();
    let error = api.my_files().await.expect_err("a redirect is an error");
    assert!(matches!(error, ApiError::Http { status: 302 }), "{error}");
    assert!(fake.requests_to("addresses").is_empty(), "not followed");
}

#[tokio::test]
async fn timeouts_are_retried_three_times() {
    let fake = FakeProton::start().await;
    let api = ApiClient::new(
        ApiClientConfig {
            metadata_timeout: Duration::from_millis(200),
            ..config(&fake)
        },
        Arc::new(OpenGate),
    )
    .expect("client");
    let (uid, access_token, refresh_token) = fake.create_session();
    api.set_session(Some(Session {
        uid,
        access_token,
        refresh_token,
    }));
    for _ in 0..3 {
        fake.inject(Fault::Delay {
            path: "my-files".to_owned(),
            millis: 1000,
        });
    }
    let error = api.my_files().await.expect_err("all three time out");
    assert!(matches!(error, ApiError::Timeout), "{error}");
    assert_eq!(fake.requests_to("my-files").len(), 3);
}

// --- Account ------------------------------------------------------------------

#[tokio::test]
async fn account_keys_and_addresses_parse() {
    let account = Account {
        user: json!({
            "ID": "user-1", "Name": "tester",
            "Keys": [{ "ID": "uk1", "PrivateKey": "armored", "Primary": 1, "Active": 1 }],
        }),
        addresses: json!([{
            "ID": "address-1", "Email": ME, "Status": 1,
            "Keys": [{ "ID": "ak1", "PrivateKey": "armored", "Token": "tok", "Signature": "sig",
                       "Primary": 1, "Active": 1, "Flags": 3 }],
        }]),
        public_keys: [(
            "friend@proton.me".to_owned(),
            json!([{ "PublicKey": "pub", "Flags": 3 }]),
        )]
        .into(),
        ..Account::default()
    };
    let fake = FakeProton::start_with(account).await;
    let api = client(&fake);
    let (uid, access_token, refresh_token) = fake.create_session();
    api.set_session(Some(Session {
        uid,
        access_token,
        refresh_token,
    }));

    let user = api.user().await.expect("user");
    assert_eq!(user.keys[0].id, "uk1");
    assert_eq!(user.keys[0].primary, 1);
    let addresses = api.addresses().await.expect("addresses");
    assert_eq!(addresses[0].email, ME);
    assert_eq!(addresses[0].keys[0].token.as_deref(), Some("tok"));
    let keys = api
        .public_keys("friend@proton.me")
        .await
        .expect("public keys");
    assert_eq!(keys[0].public_key, "pub");
    let query = fake.requests_to("keys/all")[0].query.clone();
    let mut params: Vec<&str> = query.split('&').collect();
    params.sort_unstable();
    assert_eq!(params, ["Email=friend@proton.me", "InternalOnly=1"]);
}

// --- Discovery and events -----------------------------------------------------

#[tokio::test]
async fn my_files_gives_volume_share_and_root_in_one_call() {
    let (fake, api) = logged_in().await;
    let my_files = api.my_files().await.expect("my files");
    assert_eq!(my_files.volume_id().as_str(), fake.volume_id());
    assert_eq!(my_files.share.address_id.as_str(), "address-1");
    assert_eq!(my_files.link.link.link_id.as_str(), fake.root_id());
    assert_eq!(my_files.link.link.link_type, LinkType::Folder);
    assert!(my_files.link.folder.is_some());
    let volume = api.volume(my_files.volume_id()).await.expect("volume");
    assert!(volume.max_space.is_some());
}

#[tokio::test]
async fn events_report_changes_after_the_cursor() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let cursor = api.latest_volume_event(&vol).await.expect("latest");
    let folder = api
        .create_folder(&vol, &folder_body(&root(&fake), 1))
        .await
        .expect("mkdir");
    let page = api.volume_events(&vol, &cursor).await.expect("events");
    assert_eq!(page.events.len(), 1);
    assert_eq!(page.events[0].event_type, EventType::Create);
    assert_eq!(page.events[0].link_id(), &folder);
    assert!(!page.more && !page.refresh);
    let empty = api
        .volume_events(&vol, &page.event_id)
        .await
        .expect("no news");
    assert!(empty.events.is_empty());
    let lost = api
        .volume_events(&vol, &proton_api::EventId::new("gone"))
        .await
        .expect("refresh");
    assert!(lost.refresh, "an unknown cursor asks for a full re-listing");
}

// --- Listing --------------------------------------------------------------

fn seed_children(fake: &FakeProton, count: u32) {
    for n in 0..count {
        fake.add_link(LinkSeed {
            id: format!("child-{n}"),
            parent: Some(fake.root_id()),
            is_folder: n % 2 == 0,
            name: format!("name-{n}"),
            hash: hash(1000 + n),
        });
    }
}

#[tokio::test]
async fn children_are_paged_with_anchors() {
    let (fake, api) = logged_in().await;
    seed_children(&fake, 5);
    fake.set_children_page_size(2);
    let (vol, root) = (volume(&fake), root(&fake));
    let mut all = Vec::new();
    let mut anchor = None;
    loop {
        let page = api
            .children(&vol, &root, anchor.as_ref())
            .await
            .expect("page");
        all.extend(page.link_ids);
        if !page.more {
            break;
        }
        anchor = page.anchor_id;
    }
    assert_eq!(all.len(), 5);
    assert_eq!(fake.requests_to("children").len(), 3);
}

#[tokio::test]
async fn details_come_in_one_batch_and_skip_missing_links() {
    let (fake, api) = logged_in().await;
    seed_children(&fake, 3);
    let ids = ["child-0", "child-1", "missing"].map(LinkId::new);
    let details = api
        .link_details(&volume(&fake), &ids)
        .await
        .expect("details");
    assert_eq!(details.len(), 2);
    let file = details
        .iter()
        .find(|d| d.link.link_id.as_str() == "child-1")
        .expect("file");
    assert_eq!(file.link.link_type, LinkType::File);
    let revision = file
        .file
        .as_ref()
        .and_then(|f| f.active_revision.as_ref())
        .expect("revision");
    assert_eq!(revision.revision_id.as_str(), "child-1-rev");
    assert_eq!(fake.requests_to("/links").len(), 1);
}

#[tokio::test]
#[should_panic(expected = "at most 100 links")]
async fn details_refuse_more_than_a_batch() {
    let (fake, api) = logged_in().await;
    let ids: Vec<LinkId> = (0..101).map(|n| LinkId::new(format!("l{n}"))).collect();
    let _ = api.link_details(&volume(&fake), &ids).await;
}

// --- Changes ------------------------------------------------------------------

#[tokio::test]
async fn create_folder_and_name_conflicts() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let folder = api
        .create_folder(&vol, &folder_body(&root(&fake), 7))
        .await
        .expect("mkdir");
    let sent = fake.requests_to("/folders")[0]
        .json
        .clone()
        .expect("JSON body");
    for field in [
        "ParentLinkID",
        "Name",
        "Hash",
        "NodeKey",
        "NodePassphrase",
        "NodePassphraseSignature",
        "NodeHashKey",
        "SignatureAddress",
    ] {
        assert!(sent.get(field).is_some(), "{field} is sent");
    }
    let error = api
        .create_folder(&vol, &folder_body(&root(&fake), 7))
        .await
        .expect_err("taken");
    assert_eq!(
        error.already_exists(),
        Some(Some(folder.as_str().to_owned()))
    );
}

#[tokio::test]
async fn rename_checks_the_original_hash() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let folder = api
        .create_folder(&vol, &folder_body(&root(&fake), 1))
        .await
        .expect("mkdir");
    let rename = RenameLink {
        name: "new-name".to_owned(),
        hash: Some(hash(2)),
        name_signature_email: ME.to_owned(),
        original_hash: Some(hash(1)),
    };
    api.rename_link(&vol, &folder, &rename)
        .await
        .expect("rename");
    let stale = api
        .rename_link(&vol, &folder, &rename)
        .await
        .expect_err("hash is now 2");
    assert!(stale.is_out_of_sync(), "{stale}");
}

#[tokio::test]
async fn moves_are_batched_with_per_link_results() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let target = api
        .create_folder(&vol, &folder_body(&root(&fake), 1))
        .await
        .expect("target");
    let a = api
        .create_folder(&vol, &folder_body(&root(&fake), 2))
        .await
        .expect("a");
    let b = api
        .create_folder(&vol, &folder_body(&root(&fake), 3))
        .await
        .expect("b");
    let item = |link: &LinkId, original: u32, new: u32| MoveItem {
        link_id: link.clone(),
        name: "re-encrypted".to_owned(),
        hash: hash(new),
        original_hash: hash(original),
        node_passphrase: "re-encrypted-passphrase".to_owned(),
        node_passphrase_signature: None,
    };
    let moves = MoveMultiple {
        parent_link_id: target.clone(),
        links: vec![item(&a, 2, 20), item(&b, 99, 30)],
        name_signature_email: ME.to_owned(),
        signature_email: None,
    };
    let results = api.move_links(&vol, &moves).await.expect("one call");
    assert!(results[0].result.is_ok());
    assert!(
        results[1]
            .result
            .as_ref()
            .is_err_and(ApiError::is_out_of_sync)
    );
    let after_move = fake.link(a.as_str()).expect("a exists");
    assert_eq!(after_move["Link"]["ParentLinkID"], target.as_str());
    let sent = &fake.requests_to("move-multiple")[0];
    let body = sent.json.as_ref().expect("JSON body");
    assert!(
        body.get("SignatureEmail").is_none(),
        "only for anonymously signed items"
    );
    assert!(body["Links"][0].get("NodePassphraseSignature").is_none());

    // A signed item with a new passphrase signature is refused, as Proton does.
    let signed_again = MoveMultiple {
        parent_link_id: target.clone(),
        links: vec![MoveItem {
            node_passphrase_signature: Some("new-signature".to_owned()),
            ..item(&b, 3, 30)
        }],
        name_signature_email: ME.to_owned(),
        signature_email: Some(ME.to_owned()),
    };
    let results = api.move_links(&vol, &signed_again).await.expect("one call");
    assert!(results[0].result.is_err(), "{:?}", results[0].result);
    assert_eq!(fake.requests_to("move-multiple").len(), 2);
}

#[tokio::test]
async fn trash_restore_and_list_the_trash() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let a = api
        .create_folder(&vol, &folder_body(&root(&fake), 1))
        .await
        .expect("a");
    let results = api
        .trash_links(&vol, std::slice::from_ref(&a))
        .await
        .expect("trash");
    assert!(results[0].result.is_ok());
    assert_eq!(
        api.trashed_links(&vol).await.expect("trash list"),
        vec![a.clone()]
    );
    let restored = api
        .restore_links(&vol, std::slice::from_ref(&a))
        .await
        .expect("restore");
    assert!(restored[0].result.is_ok());
    let trash = api.trashed_links(&vol).await.expect("trash list");
    assert_eq!(
        trash,
        Vec::<LinkId>::new(),
        "restored links leave the trash"
    );
}

#[tokio::test]
async fn the_trash_is_listed_in_pages() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let ids: Vec<LinkId> = (0..501).map(|i| LinkId::new(format!("t{i:03}"))).collect();
    for (i, id) in ids.iter().enumerate() {
        fake.add_link(LinkSeed {
            id: id.to_string(),
            parent: Some(fake.root_id()),
            is_folder: true,
            name: format!("name {id}"),
            hash: format!("{i:064x}"),
        });
    }
    for chunk in ids.chunks(TRASH_BATCH) {
        api.trash_links(&vol, chunk).await.expect("trash");
    }
    fake.clear_requests();
    let mut trashed = api.trashed_links(&vol).await.expect("trash list");
    trashed.sort();
    assert_eq!(trashed, ids);
    let pages = fake.requests_to("/trash");
    assert_eq!(pages.len(), 2, "500, then 1");
    assert!(pages[1].query.contains("Page=1"), "{}", pages[1].query);
    assert!(
        pages[1].query.contains("PageSize=500"),
        "{}",
        pages[1].query
    );
}

#[tokio::test]
async fn delete_drafts_refuses_active_items() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let active = api
        .create_folder(&vol, &folder_body(&root(&fake), 1))
        .await
        .expect("mkdir");
    let results = api
        .delete_drafts(&vol, std::slice::from_ref(&active))
        .await
        .expect("call");
    assert!(
        results[0].result.is_err(),
        "an active folder is not a draft"
    );
    assert!(fake.link(active.as_str()).is_some(), "nothing was deleted");
}

// --- Uploads and downloads ----------------------------------------------------

fn draft_body(parent: &LinkId, n: u32, size: u64) -> CreateFileDraft {
    CreateFileDraft {
        parent_link_id: parent.clone(),
        name: format!("file-{n}"),
        hash: hash(n),
        mime_type: "text/plain".to_owned(),
        node_key: "node-key".to_owned(),
        node_passphrase: "node-passphrase".to_owned(),
        node_passphrase_signature: "node-passphrase-signature".to_owned(),
        content_key_packet: content_key_packet(),
        content_key_packet_signature: "packet-signature".to_owned(),
        signature_address: ME.to_owned(),
        client_uid: CLIENT_UID.to_owned(),
        intended_upload_size: proton_api::intended_upload_size(size),
    }
}

#[tokio::test]
async fn large_upload_then_download_round_trips() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let blocks: Vec<Vec<u8>> = vec![vec![1u8; 300_000], vec![2u8; 5]];
    let draft = api
        .create_file_draft(&vol, &draft_body(&root(&fake), 1, 300_005))
        .await
        .expect("draft");
    let sent = fake.requests_to("/files")[0]
        .json
        .clone()
        .expect("JSON body");
    assert_eq!(
        sent["IntendedUploadSize"], 300_000,
        "rounded down to 100 000"
    );
    assert_eq!(sent["ClientUID"], CLIENT_UID);

    let verification = api
        .verification_data(&vol, &draft.link_id, &draft.revision_id)
        .await
        .expect("verification");
    assert_eq!(verification.verification_code.len(), 32);

    let uploaded: Vec<UploadedBlock> = blocks
        .iter()
        .enumerate()
        .map(|(i, data)| UploadedBlock {
            index: u32::try_from(i + 1).expect("small index"),
            enc_signature: format!("enc-signature-{i}"),
            verification_token: token_for(&verification.verification_code, data),
        })
        .collect();
    let targets = api
        .request_block_upload(&BlockUploadRequest {
            address_id: proton_api::AddressId::new("address-1"),
            volume_id: vol.clone(),
            link_id: draft.link_id.clone(),
            revision_id: draft.revision_id.clone(),
            blocks: uploaded,
        })
        .await
        .expect("upload links");
    assert_eq!(targets.len(), 2);
    for target in &targets {
        let data = blocks[target.index as usize - 1].clone();
        api.upload_block(target, Bytes::from(data))
            .await
            .expect("block upload");
    }
    api.commit_revision(
        &vol,
        &draft.link_id,
        &draft.revision_id,
        &CommitRevision {
            manifest_signature: "manifest".to_owned(),
            signature_address: ME.to_owned(),
            xattr: "xattr".to_owned(),
        },
    )
    .await
    .expect("commit");

    let details = api
        .link_details(&vol, std::slice::from_ref(&draft.link_id))
        .await
        .expect("details");
    let active = details[0]
        .file
        .as_ref()
        .and_then(|f| f.active_revision.as_ref())
        .expect("active");
    assert_eq!(active.revision_id, draft.revision_id);
    assert_eq!(active.xattr.as_deref(), Some("xattr"));

    // A thumbnail added by one of Proton's apps comes with the block list.
    fake.add_thumbnail(draft.link_id.as_str(), &[7u8; 32]);
    let first = api
        .revision_blocks(&vol, &draft.link_id, &draft.revision_id, 1, 20)
        .await
        .expect("blocks page");
    assert_eq!(first.thumbnails.len(), 1);
    assert_eq!(first.thumbnails[0].hash, BASE64.encode([7u8; 32]));
    assert_eq!(first.thumbnails[0].thumbnail_type, 1);

    // Download one block per page to exercise paging.
    let downloaded = download_one_block_per_page(&api, &vol, &draft).await;
    assert_eq!(downloaded, blocks);
}

/// Downloads a revision's blocks, asking for one block per page.
async fn download_one_block_per_page(
    api: &ApiClient,
    vol: &VolumeId,
    draft: &FileDraft,
) -> Vec<Vec<u8>> {
    let mut downloaded = Vec::new();
    let mut from = 1;
    loop {
        let page = api
            .revision_blocks(vol, &draft.link_id, &draft.revision_id, from, 1)
            .await
            .expect("blocks page");
        assert_eq!(page.manifest_signature.as_deref(), Some("manifest"));
        let Some(block) = page.blocks.first() else {
            break;
        };
        let data = api
            .download_block(
                block.bare_url.as_deref().expect("url"),
                block.token.as_deref().expect("token"),
            )
            .await
            .expect("block download");
        assert_eq!(
            BASE64.encode(Sha256::digest(&data)),
            block.hash,
            "hash matches content"
        );
        downloaded.push(data.to_vec());
        from = block.index + 1;
    }
    downloaded
}

#[tokio::test]
async fn a_wrong_verification_token_is_rejected() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let draft = api
        .create_file_draft(&vol, &draft_body(&root(&fake), 1, 10))
        .await
        .expect("draft");
    let targets = api
        .request_block_upload(&BlockUploadRequest {
            address_id: proton_api::AddressId::new("address-1"),
            volume_id: vol.clone(),
            link_id: draft.link_id.clone(),
            revision_id: draft.revision_id.clone(),
            blocks: vec![UploadedBlock {
                index: 1,
                enc_signature: "sig".to_owned(),
                verification_token: vec![0; 32],
            }],
        })
        .await
        .expect("links");
    let error = api
        .upload_block(&targets[0], Bytes::from_static(b"data that doesn't match"))
        .await
        .expect_err("verification fails");
    assert_eq!(error.code(), Some(200_501));
}

#[tokio::test]
async fn a_new_revision_draft_can_be_dropped() {
    let (fake, api) = logged_in().await;
    seed_children(&fake, 2);
    let vol = volume(&fake);
    let file = LinkId::new("child-1");
    let current = proton_api::RevisionId::new("child-1-rev");
    let revision = api
        .create_revision_draft(&vol, &file, &current, CLIENT_UID, 50)
        .await
        .expect("revision draft");
    let sent = fake.requests_to("/revisions")[0]
        .json
        .clone()
        .expect("JSON body");
    assert!(
        sent["IntendedUploadSize"].is_null(),
        "small sizes aren't sent"
    );
    api.delete_revision(&vol, &file, &revision)
        .await
        .expect("drop draft");
}

fn small_file(parent: &LinkId, n: u32, block: Option<&[u8]>) -> NewSmallFile {
    let packet = content_key_packet();
    let code = BASE64.decode(&packet).expect("base64")[32..].to_vec();
    NewSmallFile {
        parent_link_id: parent.clone(),
        name: format!("small-{n}"),
        name_hash: hash(n),
        node_key: "node-key".to_owned(),
        node_passphrase: "node-passphrase".to_owned(),
        node_passphrase_signature: "node-passphrase-signature".to_owned(),
        signature_email: ME.to_owned(),
        mime_type: "text/plain".to_owned(),
        content_key_packet: packet,
        content_key_packet_signature: "packet-signature".to_owned(),
        manifest_signature: "manifest".to_owned(),
        content_block_enc_signature: block.map(|_| "enc-signature".to_owned()),
        content_block_verification_token: block
            .map(|b| proton_api::encode_token(&token_for(&code, b))),
        xattr: "xattr".to_owned(),
    }
}

#[tokio::test]
async fn small_files_go_up_in_one_request() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let content = b"hello, drive";
    let created = api
        .upload_small_file(
            &vol,
            &small_file(&root(&fake), 1, Some(content)),
            Some(Bytes::from_static(content)),
        )
        .await
        .expect("small upload");
    assert_eq!(
        fake.active_block(created.link_id.as_str(), 1).as_deref(),
        Some(&content[..])
    );
    let request = &fake.requests_to("files/small")[0];
    assert_eq!(
        request.parts,
        vec!["Metadata".to_owned(), "ContentBlock".to_owned()]
    );

    let empty = api
        .upload_small_file(&vol, &small_file(&root(&fake), 2, None), None)
        .await
        .expect("empty file");
    assert!(fake.active_block(empty.link_id.as_str(), 1).is_none());

    let packet = BASE64.decode(content_key_packet()).expect("base64");
    let new_content = b"hello again";
    let revision = NewSmallRevision {
        current_revision_id: created.revision_id.clone(),
        signature_email: ME.to_owned(),
        manifest_signature: "manifest-2".to_owned(),
        content_block_enc_signature: Some("enc-signature-2".to_owned()),
        content_block_verification_token: Some(proton_api::encode_token(&token_for(
            &packet[32..],
            new_content,
        ))),
        xattr: "xattr-2".to_owned(),
    };
    let updated = api
        .upload_small_revision(
            &vol,
            &created.link_id,
            &revision,
            Some(Bytes::from_static(new_content)),
        )
        .await
        .expect("small revision");
    assert_ne!(updated.revision_id, created.revision_id);
    assert_eq!(
        fake.active_block(created.link_id.as_str(), 1).as_deref(),
        Some(&new_content[..])
    );
}

#[tokio::test]
async fn pending_drafts_are_found_by_client_uid() {
    let (fake, api) = logged_in().await;
    let vol = volume(&fake);
    let draft = api
        .create_file_draft(&vol, &draft_body(&root(&fake), 5, 10))
        .await
        .expect("draft");
    let result = api
        .check_available_hashes(&vol, &root(&fake), &[hash(5), hash(6)], Some(CLIENT_UID))
        .await
        .expect("check");
    assert_eq!(result.available_hashes, vec![hash(6)]);
    assert_eq!(result.pending_hashes[0].link_id, draft.link_id);
    assert_eq!(
        result.pending_hashes[0].client_uid.as_deref(),
        Some(CLIENT_UID)
    );
    let results = api
        .delete_drafts(&vol, std::slice::from_ref(&draft.link_id))
        .await
        .expect("delete");
    assert!(results[0].result.is_ok(), "drafts can be removed");
}
