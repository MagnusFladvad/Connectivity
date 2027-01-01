//! Transport: headers, retries, session renewal, and asking the account's gate.
//!
//! Before every request the client asks its [`Gate`], and tells it what came
//! back. How long to wait after a 429 and when to stop is the gate's to decide
//! (docs/apis/account-protection.md). The other retry rules follow Proton's
//! JS SDK (`internal/apiService/apiService.ts`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use account_guard::{Answer, CallKind, Gate, Sign, call_label};
use bytes::Bytes;
use reqwest::header::{
    ACCEPT, AUTHORIZATION, CONTENT_TYPE, DATE, HeaderMap, HeaderValue, RETRY_AFTER,
};
use reqwest::{Method, StatusCode, multipart};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::watch;

use crate::auth::HumanCheck;
use crate::error::{ApiError, ErrorBody, code};
use crate::session::{Renewer, Session, SessionSaver};
use crate::signs::{self, Setting};

/// Wait before retrying a 5xx or a timeout.
const SERVER_ERROR_WAIT: Duration = Duration::from_secs(1);
/// Tries for a request that times out or hits a network error.
const MAX_TRANSIENT_TRIES: u32 = 3;
/// How long an upload may be stuck before its connection is given up.
const UPLOAD_STALLED: Duration = Duration::from_mins(1);

/// Proton's API for third-party Drive apps.
pub const PROTON: &str = "https://drive-api.proton.me/";

/// Proton's API for mail, which Proton Mail Bridge uses for all it does.
pub const PROTON_MAIL: &str = "https://mail-api.proton.me/";

/// Settings for [`ApiClient`].
#[derive(Clone, Debug)]
pub struct ApiClientConfig {
    /// API base URL, with trailing slash.
    pub base_url: String,
    /// Value of `x-pm-appversion`, e.g. `external-drive-connectivity@0.1.0-alpha`.
    pub app_version: String,
    /// Value of `User-Agent`.
    pub user_agent: String,
    /// Timeout for metadata calls.
    pub metadata_timeout: Duration,
    /// Timeout for block uploads and downloads, in total.
    pub storage_timeout: Duration,
    /// Longest wait for data on any connection but an upload's.
    pub read_timeout: Duration,
    /// Wait before retrying a network error.
    pub network_error_wait: Duration,
    /// Pin the API host to Proton's keys over HTTPS.
    pub pin_certificates: bool,
}

/// The app version Proton is told: `external-drive-connectivity@<semver>-<channel>`,
/// from the workspace version. The channel is its pre-release label
/// (`0.1.0-alpha` → `alpha`), and `stable` for a version without one.
fn app_version() -> String {
    let channel = match env!("CARGO_PKG_VERSION_PRE") {
        "" => "stable",
        pre => pre,
    };
    format!(
        "external-drive-connectivity@{}.{}.{}-{channel}",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    )
}

impl ApiClientConfig {
    /// The usual settings for the API at `base_url`.
    #[must_use]
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            app_version: app_version(),
            user_agent: format!("Connectivity/{} (Linux)", env!("CARGO_PKG_VERSION")),
            metadata_timeout: Duration::from_secs(30),
            storage_timeout: Duration::from_mins(10),
            read_timeout: Duration::from_mins(1),
            network_error_wait: Duration::from_secs(5),
            pin_certificates: true,
        }
    }

    /// The settings for a session made with the password. Proton has no name
    /// for apps like ours there: `Other` is what other people's projects say.
    /// Our own name is in the user agent.
    #[must_use]
    pub fn for_password(base_url: impl Into<String>) -> Self {
        Self {
            app_version: "Other".to_owned(),
            ..Self::new(base_url)
        }
    }
}

impl Default for ApiClientConfig {
    fn default() -> Self {
        Self::new(PROTON)
    }
}

/// Whether a call carries the session.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Auth {
    /// Logged-in call.
    Session,
    /// Login and refresh calls.
    None,
    /// A sign-in with the password: no session, and sent only once.
    Password,
    /// The second step of one: with its session, and sent only once.
    SecondStep,
}

/// What a request sends.
pub(crate) enum Body {
    Empty,
    Json(Vec<u8>),
    /// JSON, with the human check that the user passed for it.
    Checked(Vec<u8>, HumanCheck),
    /// The single-request small upload: JSON `Metadata`, an optional block and
    /// an optional thumbnail.
    SmallUpload {
        metadata: Vec<u8>,
        block: Option<Bytes>,
        thumbnail: Option<Bytes>,
    },
    /// Form fields, as the attachment upload wants them.
    Form(Vec<(&'static str, Field)>),
}

/// The value of a form field.
#[derive(Clone)]
pub(crate) enum Field {
    Text(String),
    /// Bytes, sent as a file.
    File(Bytes),
}

impl Body {
    pub(crate) fn json(value: &impl Serialize) -> Result<Self, ApiError> {
        serde_json::to_vec(value)
            .map(Body::Json)
            .map_err(|e| ApiError::Decode(format!("can't encode request: {e}")))
    }
}

/// The open connections.
#[derive(Clone)]
struct Connections {
    /// For all but uploads.
    usual: reqwest::Client,
    /// For uploads, without `read_timeout`: it would run from the start, and
    /// end every upload that takes longer. The system ends a connection that
    /// takes no more data ([`UPLOAD_STALLED`]).
    uploads: reqwest::Client,
}

impl Connections {
    fn new(config: &ApiClientConfig) -> Result<Self, ApiError> {
        let build = |builder: reqwest::ClientBuilder| {
            builder
                .build()
                .map_err(|e| ApiError::Network(format!("can't set up HTTPS: {e}")))
        };
        Ok(Self {
            usual: build(settings(config)?.read_timeout(config.read_timeout))?,
            uploads: build(settings(config)?.tcp_user_timeout(UPLOAD_STALLED))?,
        })
    }
}

/// The client, for one account.
pub struct ApiClient {
    config: ApiClientConfig,
    http: RwLock<Connections>,
    gate: Arc<dyn Gate>,
    session: watch::Sender<Option<Session>>,
    refresh_lock: tokio::sync::Mutex<()>,
    saver: Mutex<Option<Arc<dyn SessionSaver>>>,
    renewer: Mutex<Option<Arc<dyn Renewer>>>,
    requests_sent: AtomicU64,
}

impl ApiClient {
    /// Creates a client without a session. It asks `gate` before every request.
    pub fn new(config: ApiClientConfig, gate: Arc<dyn Gate>) -> Result<Self, ApiError> {
        let http = Connections::new(&config)?;
        let (session, _) = watch::channel(None);
        Ok(Self {
            http: RwLock::new(http),
            gate,
            session,
            refresh_lock: tokio::sync::Mutex::new(()),
            saver: Mutex::new(None),
            renewer: Mutex::new(None),
            requests_sent: AtomicU64::new(0),
            config,
        })
    }

    /// The API's base URL, ending in `/`.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.config.base_url
    }

    /// The current session, if logged in.
    #[must_use]
    pub fn session(&self) -> Option<Session> {
        self.session.borrow().clone()
    }

    /// Sets (or clears) the session, e.g. after login or when loading a stored one.
    pub fn set_session(&self, session: Option<Session>) {
        self.session.send_replace(session);
    }

    /// Has refreshed sessions kept before they are used: a refresh
    /// waits for `saver` to store the new tokens, then carries on.
    pub fn set_session_saver(&self, saver: Arc<dyn SessionSaver>) {
        *self.saver.lock().unwrap_or_else(PoisonError::into_inner) = Some(saver);
    }

    /// Has someone else renew the session: apps ask Connectivity, because a
    /// refresh token works only once.
    pub fn set_renewer(&self, renewer: Arc<dyn Renewer>) {
        *self.renewer.lock().unwrap_or_else(PoisonError::into_inner) = Some(renewer);
    }

    /// Notifies on every session change, including refreshes: the receiver must
    /// store the new tokens, because refresh tokens rotate.
    #[must_use]
    pub fn subscribe_session(&self) -> watch::Receiver<Option<Session>> {
        self.session.subscribe()
    }

    /// Drops all open connections. Call after a network change or wake-up
    ///: otherwise requests wait on dead connections.
    pub fn reset_connections(&self) -> Result<(), ApiError> {
        let fresh = Connections::new(&self.config)?;
        *self.http.write().unwrap_or_else(PoisonError::into_inner) = fresh;
        Ok(())
    }

    /// Requests sent so far (including retries), for the budget check.
    #[must_use]
    pub fn requests_sent(&self) -> u64 {
        self.requests_sent.load(Ordering::Relaxed)
    }

    pub(crate) async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.call(Method::GET, path, Body::Empty, Auth::Session)
            .await
    }

    /// Reads any address, as Proton answers it. For live tests that record
    /// what an answer holds; everything else uses the typed calls.
    pub async fn read_raw(&self, path: &str) -> Result<serde_json::Value, ApiError> {
        self.get(path).await
    }

    pub(crate) async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        self.call(Method::POST, path, Body::json(body)?, Auth::Session)
            .await
    }

    pub(crate) async fn put<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        self.call(Method::PUT, path, Body::json(body)?, Auth::Session)
            .await
    }

    pub(crate) async fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.call(Method::DELETE, path, Body::Empty, Auth::Session)
            .await
    }

    /// A metadata call with retries; refreshes the session once on 401.
    pub(crate) async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Body,
        auth: Auth,
    ) -> Result<T, ApiError> {
        self.call_as(CallKind::Call, method, path, body, auth).await
    }

    /// [`ApiClient::call`], for a call of another kind.
    pub(crate) async fn call_as<T: DeserializeOwned>(
        &self,
        kind: CallKind,
        method: Method,
        path: &str,
        body: Body,
        auth: Auth,
    ) -> Result<T, ApiError> {
        let (status, bytes) = self.answer(kind, method, path, body, auth).await?;
        decode(status, &bytes)
    }

    /// Downloads something that isn't JSON, such as an attachment.
    pub(crate) async fn fetch(&self, path: &str) -> Result<Bytes, ApiError> {
        let (status, bytes) = self
            .answer(
                CallKind::Transfer,
                Method::GET,
                path,
                Body::Empty,
                Auth::Session,
            )
            .await?;
        if status.is_success() {
            Ok(bytes)
        } else {
            Err(refused(status, &bytes))
        }
    }

    /// Sends a call, with retries, and returns what came back whatever it is.
    async fn answer(
        &self,
        kind: CallKind,
        method: Method,
        path: &str,
        body: Body,
        auth: Auth,
    ) -> Result<(StatusCode, Bytes), ApiError> {
        let url = format!("{}{path}", self.config.base_url);
        let setting = match auth {
            Auth::Session => Setting::Call,
            Auth::None => Setting::SignIn,
            Auth::Password | Auth::SecondStep => Setting::Password,
        };
        let label = call_label(path);
        let sort = Sort {
            kind,
            setting,
            label: &label,
        };
        // What carries files may take as long as a block does.
        let timeout = match (&body, kind) {
            (Body::Form(_), _) | (_, CallKind::Transfer) => self.config.storage_timeout,
            _ => self.config.metadata_timeout,
        };
        let mut refreshed = false;
        loop {
            let session = match auth {
                Auth::Session | Auth::SecondStep => {
                    Some(self.session().ok_or(ApiError::LoginRequired)?)
                }
                Auth::None | Auth::Password => None,
            };
            let (status, bytes) = self
                .send_with_retries(sort, |http| {
                    let mut request = http
                        .usual
                        .request(method.clone(), &url)
                        .timeout(timeout)
                        .headers(self.common_headers());
                    if let Some(session) = &session {
                        request = request.headers(session_headers(session));
                    }
                    match &body {
                        Body::Empty => request,
                        Body::Json(json) => request
                            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                            .body(json.clone()),
                        Body::Checked(json, check) => request
                            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                            .header("x-pm-human-verification-token", &check.token)
                            .header(
                                "x-pm-human-verification-token-type",
                                check.methods.join(","),
                            )
                            .body(json.clone()),
                        Body::SmallUpload {
                            metadata,
                            block,
                            thumbnail,
                        } => request.multipart(small_upload_form(
                            metadata,
                            block.as_ref(),
                            thumbnail.as_ref(),
                        )),
                        Body::Form(fields) => request.multipart(form(fields)),
                    }
                })
                .await?;

            if status == StatusCode::UNAUTHORIZED
                && auth == Auth::Session
                && !refreshed
                && let Some(session) = session
            {
                self.refresh(&session, kind).await?;
                refreshed = true;
                continue;
            }
            return Ok((status, bytes));
        }
    }

    /// A block transfer to or from a storage server (`pm-storage-token`, no session).
    pub(crate) async fn storage(
        &self,
        method: Method,
        url: &str,
        token: &str,
        block: Option<Bytes>,
    ) -> Result<Bytes, ApiError> {
        let token = HeaderValue::from_str(token)
            .map_err(|_| ApiError::Decode("storage token isn't a valid header".to_owned()))?;
        let sort = Sort {
            kind: CallKind::Transfer,
            setting: Setting::Storage,
            label: "storage/blocks",
        };
        let (status, bytes) = self
            .send_with_retries(sort, |http| {
                let http = if block.is_some() {
                    &http.uploads
                } else {
                    &http.usual
                };
                let mut request = http
                    .request(method.clone(), url)
                    .timeout(self.config.storage_timeout)
                    .headers(self.common_headers())
                    .header("pm-storage-token", token.clone());
                if let Some(block) = &block {
                    let part = multipart::Part::stream(block.clone()).file_name("blob");
                    request = request.multipart(multipart::Form::new().part("Block", part));
                }
                request
            })
            .await?;
        if status.is_success() {
            return Ok(bytes);
        }
        Err(refused(status, &bytes))
    }

    /// Makes sure the session is newer than one whose access token was
    /// refused, and returns it. Costs a call only if it isn't already.
    pub async fn renewed_session(&self, refused_access_token: &str) -> Result<Session, ApiError> {
        let session = self.session().ok_or(ApiError::LoginRequired)?;
        if session.access_token == refused_access_token {
            self.refresh(&session, CallKind::Call).await?;
        }
        self.session().ok_or(ApiError::LoginRequired)
    }

    /// Exchanges the refresh token for new tokens. Only one refresh runs at a
    /// time; callers that lost the race just pick up the new session.
    async fn refresh(&self, failed: &Session, kind: CallKind) -> Result<(), ApiError> {
        let _guard = self.refresh_lock.lock().await;
        match self.session() {
            Some(current) if current.access_token != failed.access_token => return Ok(()),
            None => return Err(ApiError::LoginRequired),
            Some(_) => {}
        }
        let renewer = self
            .renewer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(renewer) = renewer {
            let session = renewer.renew(failed).await?;
            self.set_session(Some(session));
            return Ok(());
        }
        let body = Body::json(&serde_json::json!({
            "ResponseType": "token",
            "GrantType": "refresh_token",
            "RefreshToken": failed.refresh_token,
            "RedirectURI": "https://proton.me",
        }))?;
        let url = format!("{}auth/v4/refresh", self.config.base_url);
        let sort = Sort {
            kind,
            setting: Setting::Renewal,
            label: "auth/v4/refresh",
        };
        let (status, bytes) = self
            .send_with_retries(sort, |http| {
                http.usual
                    .post(&url)
                    .timeout(self.config.metadata_timeout)
                    .headers(self.common_headers())
                    .headers(session_headers(failed))
                    .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                    .body(match &body {
                        Body::Json(json) => json.clone(),
                        _ => Vec::new(),
                    })
            })
            .await?;
        if session_is_dead(status) {
            tracing::warn!(status = status.as_u16(), "session refresh refused");
            self.set_session(None);
            return Err(ApiError::LoginRequired);
        }
        let tokens: RefreshResponse = decode(status, &bytes)?;
        let refreshed = Session {
            uid: tokens.uid.unwrap_or_else(|| failed.uid.clone()),
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
        };
        // The old refresh token is dead now: the new one is kept before any
        // call uses it, so stopping at this moment costs no sign-in.
        let saver = self
            .saver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(saver) = saver
            && let Err(error) = saver.save(&refreshed).await
        {
            tracing::warn!(%error, "can't store the refreshed session");
        }
        self.set_session(Some(refreshed));
        tracing::info!("session refreshed");
        Ok(())
    }

    /// Sends a request, retrying the way Proton's SDK does. Returns the final
    /// status and body; refusals are left to the caller.
    async fn send_with_retries(
        &self,
        sort: Sort<'_>,
        build: impl Fn(&Connections) -> reqwest::RequestBuilder,
    ) -> Result<(StatusCode, Bytes), ApiError> {
        let mut transient_tries = 0;
        let mut server_error_retried = false;
        loop {
            let pass = self.gate.enter(sort.kind, sort.label).await?;
            match self.send_once(&build, sort.setting).await {
                Ok((answer, body)) => {
                    let sign = answer.sign;
                    let status = answer.status.and_then(|s| StatusCode::from_u16(s).ok());
                    tracing::debug!(call = sort.label, ?status, ?sign, "answer");
                    pass.finish(answer).await;
                    match sign {
                        _ if sort.setting == Setting::Password => {}
                        // The gate makes the next try wait, or refuses it.
                        Sign::Wait(_) => continue,
                        Sign::ServerError if !server_error_retried => {
                            server_error_retried = true;
                            tokio::time::sleep(SERVER_ERROR_WAIT).await;
                            continue;
                        }
                        _ => {}
                    }
                    return Ok((status.unwrap_or_default(), body?));
                }
                Err(error) => {
                    pass.finish(Answer::new(Sign::NoAnswer)).await;
                    if pin_mismatch(&error) {
                        // Not worth retrying; handled like being offline.
                        return Err(ApiError::Network(crate::pins::MISMATCH.to_owned()));
                    }
                    if sort.setting == Setting::Password {
                        return Err(no_answer(&error));
                    }
                    transient_tries += 1;
                    tracing::debug!(call = sort.label, transient_tries, "no answer");
                    if transient_tries >= MAX_TRANSIENT_TRIES {
                        return Err(no_answer(&error));
                    }
                    tokio::time::sleep(if error.is_timeout() {
                        SERVER_ERROR_WAIT
                    } else {
                        self.config.network_error_wait
                    })
                    .await;
                }
            }
        }
    }

    /// Sends a request once and reads what the answer means. The body is a
    /// result of its own: the status counts even if the rest gets lost.
    async fn send_once(
        &self,
        build: &impl Fn(&Connections) -> reqwest::RequestBuilder,
        setting: Setting,
    ) -> Result<(Answer, Result<Bytes, ApiError>), reqwest::Error> {
        let http = self
            .http
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        self.requests_sent.fetch_add(1, Ordering::Relaxed);
        let response = build(&http).send().await?;
        let status = response.status();
        let retry_after = retry_after(response.headers());
        let date = response.headers().get(DATE);
        if let Some(date) = date.and_then(|date| date.to_str().ok()) {
            proton_crypto::proton_said(date);
        }
        let body = response.bytes().await.map_err(|error| no_answer(&error));
        let code = body.as_ref().ok().and_then(|body| proton_code(body));
        Ok((signs::read(setting, status, code, retry_after), body))
    }

    fn common_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.protonmail.v1+json"),
        );
        if let Ok(value) = HeaderValue::from_str(&self.config.app_version) {
            headers.insert("x-pm-appversion", value);
        }
        headers
    }
}

/// What all connections have in common.
fn settings(config: &ApiClientConfig) -> Result<reqwest::ClientBuilder, ApiError> {
    let https = config.base_url.starts_with("https://");
    let mut builder = reqwest::Client::builder()
        .user_agent(config.user_agent.clone())
        .connect_timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_mins(1))
        // Proton never redirects, and a redirect would carry `x-pm-uid` or a
        // storage token to wherever it points.
        .redirect(reqwest::redirect::Policy::none())
        .https_only(https);
    if https && config.pin_certificates {
        let host = reqwest::Url::parse(&config.base_url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .ok_or_else(|| ApiError::Network(format!("not a URL: {}", config.base_url)))?;
        let tls = crate::pins::tls_config(&host)
            .map_err(|e| ApiError::Network(format!("can't set up HTTPS: {e}")))?;
        builder = builder.use_preconfigured_tls(tls);
    }
    Ok(builder)
}

/// Whether a request failed because the certificate didn't match the pins.
fn pin_mismatch(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(error) = current {
        if error.to_string().contains(crate::pins::MISMATCH) {
            return true;
        }
        current = error.source();
    }
    false
}

/// Whether a refresh answer says the session is over: Proton refuses the
/// refresh token itself with 400, 401 or 422. Any other 4xx (a proxy's 403, a
/// 408) says nothing about it, and logging the user out for it would cost a
/// sign-in.
fn session_is_dead(status: StatusCode) -> bool {
    matches!(status.as_u16(), 400 | 401 | 422)
}

fn session_headers(session: &Session) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(uid) = HeaderValue::from_str(&session.uid) {
        headers.insert("x-pm-uid", uid);
    }
    if let Ok(mut bearer) = HeaderValue::from_str(&format!("Bearer {}", session.access_token)) {
        bearer.set_sensitive(true);
        headers.insert(AUTHORIZATION, bearer);
    }
    headers
}

fn small_upload_form(
    metadata: &[u8],
    block: Option<&Bytes>,
    thumbnail: Option<&Bytes>,
) -> multipart::Form {
    let metadata = multipart::Part::bytes(metadata.to_vec())
        .file_name("Metadata")
        .mime_str("application/json")
        .expect("static MIME type is valid");
    let mut form = multipart::Form::new().part("Metadata", metadata);
    // The number is the thumbnail's type: 1 is the smallest.
    for (name, part) in [("ContentBlock", block), ("ThumbnailBlockType_1", thumbnail)] {
        if let Some(part) = part {
            form = form.part(name, multipart::Part::stream(part.clone()).file_name(name));
        }
    }
    form
}

fn form(fields: &[(&'static str, Field)]) -> multipart::Form {
    let mut form = multipart::Form::new();
    for (name, field) in fields {
        form = match field {
            Field::Text(text) => form.text(*name, text.clone()),
            Field::File(bytes) => form.part(
                *name,
                multipart::Part::stream(bytes.clone()).file_name("blob"),
            ),
        };
    }
    form
}

/// The error in an answer to a call that doesn't answer with JSON.
fn refused(status: StatusCode, bytes: &[u8]) -> ApiError {
    match serde_json::from_slice::<ErrorBody>(bytes) {
        Ok(body) => ApiError::Api {
            status: status.as_u16(),
            code: body.code,
            message: body.error,
            details: body.details,
        },
        Err(_) => ApiError::Http {
            status: status.as_u16(),
        },
    }
}

/// How a request is counted and its answer read.
#[derive(Clone, Copy)]
struct Sort<'a> {
    kind: CallKind,
    setting: Setting,
    label: &'a str,
}

fn no_answer(error: &reqwest::Error) -> ApiError {
    if error.is_timeout() {
        ApiError::Timeout
    } else {
        ApiError::Network(error.to_string())
    }
}

/// `Retry-After` in seconds. The standard also allows a date, which Proton does
/// not send.
fn retry_after(headers: &HeaderMap) -> Option<u64> {
    headers.get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()
}

/// Proton's `Code`, if the body is JSON with one. File blocks are not JSON.
fn proton_code(body: &[u8]) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct Coded {
        #[serde(rename = "Code")]
        code: i64,
    }
    if body.first() != Some(&b'{') {
        return None;
    }
    serde_json::from_slice::<Coded>(body).ok().map(|c| c.code)
}

/// Turns a response into `T`, or into the error Proton reported.
fn decode<T: DeserializeOwned>(status: StatusCode, bytes: &[u8]) -> Result<T, ApiError> {
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(_) if !status.is_success() => {
            return Err(ApiError::Http {
                status: status.as_u16(),
            });
        }
        Err(e) => return Err(ApiError::Decode(format!("response isn't JSON: {e}"))),
    };
    let code = value.get("Code").and_then(serde_json::Value::as_i64);
    if !status.is_success() || !code.is_some_and(code::is_ok) {
        return Err(match serde_json::from_value::<ErrorBody>(value) {
            Ok(body) => ApiError::Api {
                status: status.as_u16(),
                code: body.code,
                message: body.error,
                details: body.details,
            },
            Err(_) => ApiError::Http {
                status: status.as_u16(),
            },
        });
    }
    serde_json::from_value(value).map_err(|e| ApiError::Decode(e.to_string()))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RefreshResponse {
    #[serde(rename = "UID")]
    uid: Option<String>,
    access_token: String,
    refresh_token: String,
}

#[cfg(test)]
mod tests {
    use account_guard::OpenGate;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// Uploads to a slow connection were cut off after `read_timeout`, three
    /// times, and then the app said that it was offline.
    #[tokio::test]
    async fn an_upload_may_take_longer_than_the_wait_for_data() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listens");
        let base = format!("http://{}/", listener.local_addr().expect("an address"));
        let mut config = ApiClientConfig::new(base.clone());
        config.read_timeout = Duration::from_millis(200);
        let client = ApiClient::new(config, Arc::new(OpenGate)).expect("a client");
        let block = Bytes::from(vec![7; 100_000]);
        let slow = async {
            let (mut connection, _) = listener.accept().await.expect("a connection");
            tokio::time::sleep(Duration::from_secs(1)).await;
            let mut read = 0;
            let mut buffer = vec![0; 65536];
            while read < block.len() {
                let more = connection.read(&mut buffer).await.expect("reads");
                assert!(more > 0, "the upload was cut off");
                read += more;
            }
            let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}";
            connection.write_all(answer).await.expect("answers");
        };
        let upload = client.storage(Method::POST, &base, "token", Some(block.clone()));
        let (uploaded, ()) = tokio::join!(upload, slow);
        assert_eq!(uploaded.expect("is uploaded"), "{}");
    }
}
