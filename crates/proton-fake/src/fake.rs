//! The server: one catch-all handler that records, applies faults, checks
//! headers and the session, then dispatches by method and path.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State as AxumState};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::Value;

use crate::faults::Fault;
use crate::request::{Recorded, Reply, Req, error};
use crate::routes_sharing::Received;
use crate::state::{Account, Computer, LinkSeed, ReceivedSeed, Revision, RootSeed, State};
use crate::{multipart, routes_account, routes_drive, routes_sharing, routes_upload};

type Shared = Arc<Mutex<State>>;

/// A running fake Proton API on `127.0.0.1`. Stops when dropped.
pub struct FakeProton {
    base_url: String,
    state: Shared,
    task: tokio::task::JoinHandle<()>,
}

impl FakeProton {
    /// Starts a fake with a default account.
    pub async fn start() -> Self {
        Self::start_with(Account::default()).await
    }

    /// Starts a fake with the given account.
    ///
    /// # Panics
    ///
    /// If no local port can be bound.
    pub async fn start_with(account: Account) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binding a local port for the fake server");
        let addr = listener.local_addr().expect("bound socket has an address");
        let base_url = format!("http://{addr}/");
        let state: Shared = Arc::new(Mutex::new(State::new(account, base_url.clone())));
        // Storage takes 4 MiB blocks plus their encryption overhead.
        let app = Router::new()
            .fallback(handle)
            .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
            .with_state(state.clone());
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("fake server runs");
        });
        Self {
            base_url,
            state,
            task,
        }
    }

    /// Base URL to give the client, with trailing slash.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The account's login name.
    #[must_use]
    pub fn username(&self) -> String {
        self.lock().account.username.clone()
    }

    /// The volume ID.
    #[must_use]
    pub fn volume_id(&self) -> String {
        self.lock().volume_id.clone()
    }

    /// The root folder's link ID.
    #[must_use]
    pub fn root_id(&self) -> String {
        self.lock().root_id.clone()
    }

    /// Requests received so far.
    #[must_use]
    pub fn requests(&self) -> Vec<Recorded> {
        self.lock().requests.clone()
    }

    /// Requests whose path contains `path`.
    #[must_use]
    pub fn requests_to(&self, path: &str) -> Vec<Recorded> {
        self.lock()
            .requests
            .iter()
            .filter(|r| r.path.contains(path))
            .cloned()
            .collect()
    }

    /// Forgets the recorded requests.
    pub fn clear_requests(&self) {
        self.lock().requests.clear();
    }

    /// Queues a failure for the next matching request.
    pub fn inject(&self, fault: Fault) {
        self.lock().faults.push_back(fault);
    }

    /// Makes every handed-out access token invalid (the next call gets 401,
    /// and the client must refresh).
    pub fn expire_access_tokens(&self) {
        for session in self.lock().sessions.values_mut() {
            session.access_token = format!("expired-{}", session.access_token);
        }
    }

    /// Makes every refresh token invalid (the session is dead).
    pub fn revoke_sessions(&self) {
        for session in self.lock().sessions.values_mut() {
            session.access_token = format!("revoked-{}", session.access_token);
            session.refresh_token = format!("revoked-{}", session.refresh_token);
        }
    }

    /// Changes the user's ID, so that the next sign-in counts as another
    /// account. It has the same keys and files.
    pub fn set_user_id(&self, id: &str) {
        self.lock().account.user["ID"] = id.into();
    }

    /// Creates a session directly, skipping login. Returns (uid, access, refresh).
    #[must_use]
    pub fn create_session(&self) -> (String, String, String) {
        routes_account::new_session(&mut self.lock())
    }

    /// Approves the browser sign-in shown with `user_code`, as Proton's sign-in
    /// page does: the key password goes back sealed to `fork_key` (AES-256-GCM,
    /// additional data `fork`). Returns whether such a sign-in was waiting.
    #[must_use]
    pub fn approve_fork(&self, user_code: &str, fork_key: &[u8], key_password: &str) -> bool {
        use aes_gcm::aead::{Aead, Payload};
        use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
        let Ok(cipher) = Aes256Gcm::new_from_slice(fork_key) else {
            return false;
        };
        let nonce = [9u8; 12];
        let json = serde_json::json!({ "type": "default", "keyPassword": key_password });
        let Ok(sealed) = cipher.encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: json.to_string().as_bytes(),
                aad: b"fork",
            },
        ) else {
            return false;
        };
        let payload = BASE64.encode([nonce.as_slice(), &sealed].concat());
        routes_account::fork_approve(&mut self.lock(), user_code, payload)
    }

    /// Plays the browser: opens a sign-in link (`…#payload=0:code:key:client`),
    /// signs in and approves it. Returns whether the link was good and its
    /// sign-in was waiting.
    #[must_use]
    pub fn approve_sign_in_link(&self, url: &str, key_password: &str) -> bool {
        let Some((_, encoded)) = url.split_once("#payload=") else {
            return false;
        };
        let mut bytes = Vec::new();
        let mut rest = encoded.as_bytes();
        while let Some((&b, tail)) = rest.split_first() {
            if b == b'%' && tail.len() >= 2 {
                let hex = std::str::from_utf8(&tail[..2]).unwrap_or("");
                let Ok(byte) = u8::from_str_radix(hex, 16) else {
                    return false;
                };
                bytes.push(byte);
                rest = &tail[2..];
            } else {
                bytes.push(b);
                rest = tail;
            }
        }
        let payload = String::from_utf8_lossy(&bytes);
        let parts: Vec<&str> = payload.split(':').collect();
        let [_, user_code, key, _client] = parts.as_slice() else {
            return false;
        };
        let Ok(key) = BASE64.decode(key) else {
            return false;
        };
        self.approve_fork(user_code, &key, key_password)
    }

    /// Adds a link to the drive.
    pub fn add_link(&self, seed: LinkSeed) {
        self.lock().add_seed(seed);
    }

    /// Gives the root folder real key material (for end-to-end tests with real
    /// crypto). All values are stored and returned as given.
    ///
    /// # Panics
    ///
    /// Never: the root always exists.
    pub fn set_root(&self, root: RootSeed) {
        let mut state = self.lock();
        let id = state.root_id.clone();
        state.insert_root(&id, root);
    }

    /// Adds a computer whose folders hang from `root`, under the share `share`
    /// (the fields of a share: `Key`, `Passphrase`, …). Returns the root's ID.
    ///
    /// # Panics
    ///
    /// If `share` isn't a JSON object.
    #[must_use]
    pub fn add_computer(&self, system: u8, mut share: Value, root: RootSeed) -> String {
        let mut state = self.lock();
        let id = state.next_id("computer");
        let root_id = format!("{id}-root");
        let now = state.now;
        state.insert_root(&root_id, root);
        let share_id = format!("{id}-share");
        let fields = share.as_object_mut().expect("a share is an object");
        fields.insert("ShareID".to_owned(), share_id.clone().into());
        fields.insert("VolumeID".to_owned(), state.volume_id.clone().into());
        fields.insert("LinkID".to_owned(), root_id.clone().into());
        let device = serde_json::json!({
            "Device": {
                "DeviceID": id, "VolumeID": state.volume_id, "Type": system,
                "CreateTime": now, "ModifyTime": now, "LastSyncTime": now,
                "SyncState": 1,
            },
            "Share": { "ShareID": share_id, "LinkID": root_id, "Name": "" },
        });
        state.computers.push(Computer { device, share });
        root_id
    }

    /// Lists children in pages of `size` (to test paging).
    pub fn set_children_page_size(&self, size: usize) {
        self.lock().children_page_size = size;
    }

    /// The link as the details call would return it, if it exists.
    #[must_use]
    pub fn link(&self, id: &str) -> Option<Value> {
        self.lock().details(id)
    }

    /// Stored data of a block of a file's active revision.
    #[must_use]
    pub fn active_block(&self, link: &str, index: u32) -> Option<Vec<u8>> {
        let state = self.lock();
        let revision = state.links.get(link)?.active_revision()?;
        revision.blocks.get(&index)?.data.clone()
    }

    /// Flips a byte of a stored block of a file's active revision, as a
    /// storage fault would; its recorded hash stays as uploaded.
    ///
    /// # Panics
    ///
    /// If the file, its active revision or the block doesn't exist.
    pub fn corrupt_block(&self, link: &str, index: u32) {
        let mut state = self.lock();
        let data = Self::active_revision_mut(&mut state, link)
            .blocks
            .get_mut(&index)
            .and_then(|b| b.data.as_mut())
            .expect("the block was uploaded");
        let last = data.len() - 1;
        data[last] ^= 0x01;
    }

    /// Gives the active revision of a file a thumbnail with this SHA-256
    /// (raw bytes), as Proton's apps add them.
    ///
    /// # Panics
    ///
    /// If the file has no active revision.
    pub fn add_thumbnail(&self, link: &str, hash: &[u8]) {
        let mut state = self.lock();
        let id = state.next_id("thumbnail");
        Self::active_revision_mut(&mut state, link)
            .thumbnails
            .push((id, BASE64.encode(hash)));
    }

    /// Gives the active revision of a file a thumbnail that can be fetched, as
    /// Proton's apps add them. `encrypted` is stored as given.
    ///
    /// # Panics
    ///
    /// If the file has no active revision.
    pub fn store_thumbnail(&self, link: &str, encrypted: Vec<u8>) {
        use sha2::{Digest, Sha256};
        let mut state = self.lock();
        let id = state.next_id("thumbnail");
        let hash = BASE64.encode(Sha256::digest(&encrypted));
        Self::active_revision_mut(&mut state, link)
            .thumbnails
            .push((id.clone(), hash));
        state.thumbnails.insert(id, encrypted);
    }

    /// Puts a folder of another account in its own volume and shares it with
    /// this one. Returns the folder's ID.
    ///
    /// # Panics
    ///
    /// If the seed's share or invitation isn't a JSON object.
    #[must_use]
    pub fn add_received(&self, seed: ReceivedSeed) -> String {
        let mut state = self.lock();
        let id = state.next_id("received");
        let root_id = format!("{id}-root");
        let volume = format!("{id}-volume");
        state.insert_root(&root_id, seed.root);
        let mut share = seed.share;
        let fields = share.as_object_mut().expect("a share is an object");
        fields.insert("ShareID".to_owned(), format!("{id}-share").into());
        fields.insert("VolumeID".to_owned(), volume.clone().into());
        fields.insert("LinkID".to_owned(), root_id.clone().into());
        fields.insert(
            "Memberships".to_owned(),
            serde_json::json!([{ "MemberID": format!("{id}-member") }]),
        );
        let now = state.now;
        let invitation = seed.invitation.map(|mut invitation| {
            let fields = invitation.as_object_mut().expect("an object");
            fields.insert("InvitationID".to_owned(), format!("{id}-invitation").into());
            fields.insert("CreateTime".to_owned(), now.into());
            fields.insert("Permissions".to_owned(), seed.permissions.into());
            serde_json::json!({ "Invitation": invitation })
        });
        state.received.push(Received {
            volume,
            root: root_id.clone(),
            role: seed.permissions,
            share,
            invitation,
        });
        root_id
    }

    /// Saves a public link of another account (an entry of `Bookmarks`).
    pub fn add_saved_link(&self, bookmark: Value) {
        self.lock().bookmarks.push(bookmark);
    }

    /// Plays someone who was invited to an item of this account and accepts.
    /// Returns whether there was such an invitation.
    #[must_use]
    pub fn accept_as(&self, email: &str) -> bool {
        let mut state = self.lock();
        let member = state.next_id("member");
        for shared in &mut state.shares {
            let mut waiting = shared.invitations.iter();
            if let Some(at) = waiting.position(|i| i["InviteeEmail"] == *email) {
                let mut accepted = shared.invitations.remove(at);
                accepted["MemberID"] = member.into();
                accepted["Email"] = email.into();
                shared.members.push(accepted);
                return true;
            }
        }
        false
    }

    /// Plays someone who was invited without a Proton account and now makes
    /// one. Give them public keys with [`FakeProton::set_public_keys`] too.
    pub fn register_invited(&self, email: &str) {
        for shared in &mut self.lock().shares {
            for invitation in &mut shared.external {
                if invitation["InviteeEmail"] == *email {
                    invitation["State"] = 2.into();
                }
            }
        }
    }

    /// Puts another person in an outside invitation and says they have an
    /// account now, as a dishonest server could to get at the item.
    pub fn change_invited(&self, from: &str, to: &str) {
        for shared in &mut self.lock().shares {
            for invitation in &mut shared.external {
                if invitation["InviteeEmail"] == *from {
                    invitation["InviteeEmail"] = to.into();
                    invitation["State"] = 2.into();
                }
            }
        }
    }

    /// Makes a link look made by `email`: its name and node key signed by that
    /// address, as items another address made are. The signatures stay as
    /// they are, so they verify only with the keys of whoever really signed.
    ///
    /// # Panics
    ///
    /// If there's no such link.
    pub fn set_signer(&self, link: &str, email: &str) {
        let mut state = self.lock();
        let link = state.links.get_mut(link).expect("the link exists");
        link.signature_email = Some(email.to_owned());
        link.name_signature_email = Some(email.to_owned());
    }

    /// The public keys `core/v4/keys/all` returns for `email` (a JSON array of
    /// `{"PublicKey", "Flags"}`).
    pub fn set_public_keys(&self, email: &str, keys: Value) {
        self.lock()
            .account
            .public_keys
            .insert(email.to_owned(), keys);
    }

    /// Replaces the manifest signature of a file's active revision.
    ///
    /// # Panics
    ///
    /// If the file has no active revision.
    pub fn set_manifest_signature(&self, link: &str, signature: &str) {
        let mut state = self.lock();
        Self::active_revision_mut(&mut state, link).manifest_signature = Some(signature.to_owned());
    }

    fn active_revision_mut<'a>(state: &'a mut State, link: &str) -> &'a mut Revision {
        state
            .links
            .get_mut(link)
            .and_then(|l| l.revisions.iter_mut().find(|r| r.state == 1))
            .expect("the file has an active revision")
    }

    /// Deletes a link for good, as emptying the trash in the web app does:
    /// it's gone, with a delete event.
    pub fn delete_permanently(&self, link: &str) {
        let mut state = self.lock();
        state.delete_tree(link);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for FakeProton {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle(
    AxumState(state): AxumState<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let req = parse(&method, &uri, &headers, body);
    let fault = {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.requests.push(record(&req));
        let path = req.segments.join("/");
        let position = state.faults.iter().position(|f| {
            path.contains(f.path()) && f.method().is_none_or(|m| m == method.as_str())
        });
        position.and_then(|i| state.faults.remove(i))
    };
    if let Some(fault) = fault {
        match fault {
            Fault::RateLimit { retry_after, .. } => {
                let mut headers = Vec::new();
                if let Some(secs) = retry_after {
                    headers.push(("retry-after", secs.to_string()));
                }
                return into_response(Reply::Json {
                    status: 429,
                    body: serde_json::json!({ "Code": 429, "Error": "Too many recent API requests" }),
                    headers,
                });
            }
            Fault::ServerError { .. } => {
                return into_response(Reply::Bytes {
                    status: 500,
                    body: b"oops".to_vec(),
                });
            }
            Fault::ApiError { status, code, .. } => {
                return into_response(error(status, code, "injected error"));
            }
            Fault::Redirect { location, .. } => {
                return into_response(Reply::Json {
                    status: 302,
                    body: serde_json::json!({}),
                    headers: vec![("location", location)],
                });
            }
            Fault::Delay { millis, .. } => tokio::time::sleep(Duration::from_millis(millis)).await,
            Fault::BadJson { .. } => {
                return into_response(Reply::Bytes {
                    status: 200,
                    body: b"{\"Code\": 1000, \"Links\": [".to_vec(),
                });
            }
            Fault::LoseAnswer { .. } => {
                let reply = {
                    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
                    dispatch(&mut state, &req)
                };
                return broken(into_response(reply)).await;
            }
        }
    }
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    into_response(dispatch(&mut state, &req))
}

fn dispatch(state: &mut State, req: &Req) -> Reply {
    let segments: Vec<&str> = req.segments.iter().map(String::as_str).collect();
    // Storage servers only need their token.
    if let ["storage", token] = segments.as_slice() {
        return routes_upload::storage(state, req, token);
    }
    // Proton rejects requests without a valid app version.
    match req.header("x-pm-appversion") {
        Some(v) if v.starts_with("external-drive-") && v.contains('@') => {}
        _ => return error(400, 5001, "Invalid app version"),
    }
    if req.header("accept") != Some("application/vnd.protonmail.v1+json") {
        return error(
            400,
            2001,
            "Accept header must be application/vnd.protonmail.v1+json",
        );
    }
    let method = req.method.as_str();
    match (method, segments.as_slice()) {
        ("POST", ["auth", "v4", "refresh"]) => return routes_account::refresh(state, req),
        ("GET", ["auth", "v4", "sessions", "forks"]) => return routes_account::fork_init(state),
        ("GET", ["auth", "v4", "sessions", "forks", selector]) => {
            return routes_account::fork_status(state, selector);
        }
        _ => {}
    }
    // Everything else needs a valid session.
    let uid = match routes_account::check_session(state, req) {
        Ok(uid) => uid,
        Err(reply) => return reply,
    };
    match (method, segments.as_slice()) {
        ("DELETE", ["auth", "v4"]) => routes_account::logout(state, &uid),
        ("GET", ["core", "v4", "users"]) => routes_account::user(state),
        ("GET", ["core", "v4", "addresses"]) => routes_account::addresses(state),
        ("GET", ["core", "v4", "keys", "all"]) => routes_account::public_keys(state, req),
        _ => routes_sharing::dispatch(state, req, method, &segments)
            .or_else(|| routes_drive::dispatch(state, req, method, &segments))
            .or_else(|| routes_upload::dispatch(state, req, method, &segments))
            .unwrap_or_else(|| error(404, 2501, "No such route in the fake")),
    }
}

fn parse(method: &Method, uri: &Uri, headers: &HeaderMap, body: Bytes) -> Req {
    let headers: HashMap<String, String> = headers
        .iter()
        .filter_map(|(k, v)| Some((k.as_str().to_ascii_lowercase(), v.to_str().ok()?.to_owned())))
        .collect();
    let query = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (k.to_owned(), percent_decode(v))
        })
        .collect();
    let json = serde_json::from_slice(&body).ok();
    Req {
        method: method.as_str().to_owned(),
        segments: uri
            .path()
            .split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        query,
        headers,
        body: body.to_vec(),
        json,
    }
}

fn record(req: &Req) -> Recorded {
    let parts = req
        .header("content-type")
        .filter(|ct| ct.starts_with("multipart/"))
        .and_then(|ct| multipart::parse(ct, &req.body))
        .map(|parts| parts.into_iter().map(|p| p.name).collect())
        .unwrap_or_default();
    Recorded {
        method: req.method.clone(),
        path: req.segments.join("/"),
        query: req
            .query
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&"),
        app_version: req.header("x-pm-appversion").map(str::to_owned),
        uid: req.header("x-pm-uid").map(str::to_owned),
        bearer: req
            .header("authorization")
            .is_some_and(|a| a.starts_with("Bearer ")),
        json: req.json.clone(),
        parts,
    }
}

/// The same answer, cut off halfway: the connection breaks.
async fn broken(response: Response) -> Response {
    let (mut parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    let half = bytes.slice(..bytes.len() / 2);
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    let stream = futures_util::stream::iter([
        Ok(half),
        Err(std::io::Error::other("connection lost (injected)")),
    ]);
    Response::from_parts(parts, axum::body::Body::from_stream(stream))
}

fn into_response(reply: Reply) -> Response {
    match reply {
        Reply::Json {
            status,
            body,
            headers,
        } => {
            let status = StatusCode::from_u16(status).expect("valid status");
            let mut response = (status, axum::Json(body)).into_response();
            for (name, value) in headers {
                response
                    .headers_mut()
                    .insert(name, value.parse().expect("valid header value"));
            }
            response
        }
        Reply::Bytes { status, body } => {
            (StatusCode::from_u16(status).expect("valid status"), body).into_response()
        }
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len() + 1
            && let Ok(byte) = u8::from_str_radix(value.get(i + 1..i + 3).unwrap_or(""), 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
