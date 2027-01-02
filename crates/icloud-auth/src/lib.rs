//! Checks the iCloud login that a browser already has, and reads the account's
//! storage (docs/apis/icloud.md). Nothing here changes anything at Apple.
//!
//! Every call goes through an [`account_guard::Gate`]. No call is retried: the
//! gate decides when the next one may go.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use account_guard::{Answer, CallKind, Gate, Reason, Refusal, Sign, call_label};
use browser_login::{Cookie, Wanted};
use reqwest::header::{CONTENT_TYPE, COOKIE, HeaderValue, ORIGIN, REFERER, RETRY_AFTER};
use serde_json::Value;
use zeroize::Zeroizing;

/// The cookie domains of iCloud.
pub const DOMAINS: [&str; 1] = ["icloud.com"];
/// The cookie that means "signed in".
pub const SIGNED_IN: &str = "X-APPLE-WEBAUTH-TOKEN";

const SETUP: &str = "https://setup.icloud.com/";
const VALIDATE: &str = "setup/ws/1/validate";
const STORAGE: &str = "setup/ws/1/storageUsageInfo";

/// What to ask [`browser_login::find`] for.
#[must_use]
pub fn wanted() -> Wanted {
    Wanted {
        domains: DOMAINS.map(str::to_owned).to_vec(),
        signed_in: vec![SIGNED_IN.to_owned()],
    }
}

/// Why a call gave no result. It holds no address, path or value.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The gate let no call through.
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The login ended.
    #[error("the iCloud login has ended")]
    LoginEnded,
    /// Apple wants fewer calls, for this many seconds if it said so.
    #[error("iCloud asked for fewer calls")]
    Wait(Option<u64>),
    /// A warning sign: the account should stop.
    #[error("iCloud refused the account")]
    Blocked(Reason),
    /// Any other refusal.
    #[error("iCloud answered {0}")]
    Http(u16),
    /// No answer.
    #[error("iCloud did not answer")]
    Network,
    /// An answer that is not what was expected.
    #[error("iCloud's answer could not be read")]
    Decode,
}

/// The result of [`Client::check`].
#[derive(Debug)]
pub enum Check {
    /// The login works.
    SignedIn(Box<Account>),
    /// The login works, but access to iCloud on the web is switched off, so
    /// the account's data cannot be reached. Not yet observed.
    WebAccessOff(Box<Account>),
    /// The login has ended, or there was none.
    LoginEnded,
}

/// An account, as `/validate` describes it. All of it is personal data.
pub struct Account {
    /// The account's number (`dsid`), which stays the same.
    pub id: String,
    /// The Apple Account's address. Not yet observed.
    pub address: Option<String>,
    /// The user's name. Not yet observed.
    pub name: Option<String>,
    /// The address of each service's host, by Apple's name for the service,
    /// such as `drivews`.
    pub services: BTreeMap<String, String>,
    /// The cookies that Apple set anew in this session, such as by the check.
    /// They are not written back to the browser.
    pub renewed: Vec<Cookie>,
    /// All cookies, the renewed ones in place of the old.
    cookies: Vec<Cookie>,
}

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account")
            .field("services", &self.services.len())
            .field("renewed", &self.renewed.len())
            .finish_non_exhaustive()
    }
}

/// The account's storage, in bytes. Neither number has been observed yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Storage {
    /// Used. Not yet observed.
    pub used: Option<u64>,
    /// All there is. Not yet observed.
    pub total: Option<u64>,
}

/// Calls iCloud for one account.
pub struct Client {
    http: reqwest::Client,
    gate: Arc<dyn Gate>,
}

impl Client {
    /// A client that asks `gate` before every call.
    pub fn new(gate: Arc<dyn Gate>) -> Result<Self, Error> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Connectivity/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            // A redirect would carry the login to wherever it points.
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .build()
            .map_err(|_| Error::Network)?;
        Ok(Self { http, gate })
    }

    /// Checks a login, as found in a browser.
    pub async fn check(&self, cookies: &[Cookie]) -> Result<Check, Error> {
        let signed_in = cookies
            .iter()
            .any(|cookie| cookie.name == SIGNED_IN && !cookie.value().is_empty());
        if !signed_in {
            return Ok(Check::LoginEnded);
        }
        let mut cookies = cookies.to_vec();
        let (body, set) = match self.post(VALIDATE, None, &cookies).await {
            Ok(answer) => answer,
            Err(Error::LoginEnded) => return Ok(Check::LoginEnded),
            Err(error) => return Err(error),
        };
        let parsed = parse_account(&body)?;
        let mut renewed = Vec::new();
        merge(&mut cookies, &mut renewed, set);
        let account = Box::new(Account {
            id: parsed.id,
            address: parsed.address,
            name: parsed.name,
            services: parsed.services,
            renewed,
            cookies,
        });
        Ok(if parsed.web_access_off {
            Check::WebAccessOff(account)
        } else {
            Check::SignedIn(account)
        })
    }

    /// Reads the storage of an account that [`Client::check`] answered.
    pub async fn storage(&self, account: &mut Account) -> Result<Storage, Error> {
        let (body, set) = self
            .post(STORAGE, Some(&account.id), &account.cookies)
            .await?;
        merge(&mut account.cookies, &mut account.renewed, set);
        parse_storage(&body)
    }

    /// Sends one call, and tells the gate what came back.
    async fn post(
        &self,
        path: &str,
        dsid: Option<&str>,
        cookies: &[Cookie],
    ) -> Result<(Vec<u8>, Vec<Set>), Error> {
        let mut request = self
            .http
            .post(format!("{SETUP}{path}"))
            .header(CONTENT_TYPE, "text/plain")
            .header(ORIGIN, "https://www.icloud.com")
            .header(REFERER, "https://www.icloud.com/")
            .header(COOKIE, cookie_header(cookies)?)
            .body(String::new());
        if let Some(dsid) = dsid {
            request = request.query(&[("dsid", dsid)]);
        }
        let pass = self.gate.enter(CallKind::Call, &call_label(path)).await?;
        let Ok(response) = request.send().await else {
            pass.finish(Answer::new(Sign::NoAnswer)).await;
            return Err(Error::Network);
        };
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()?.trim().parse().ok());
        let set: Vec<Set> = response
            .cookies()
            .map(|cookie| Set::from(&cookie))
            .collect();
        // The status counts even if the rest gets lost.
        let body = response.bytes().await;
        let answer = classify(status, body.as_deref().unwrap_or_default(), retry_after);
        let sign = answer.sign;
        pass.finish(answer).await;
        match sign {
            Sign::Fine => Ok((body.map_err(|_| Error::Network)?.to_vec(), set)),
            Sign::SignInAgain => Err(Error::LoginEnded),
            Sign::Wait(seconds) => Err(Error::Wait(seconds)),
            Sign::Stop(reason) | Sign::StopService(reason) => Err(Error::Blocked(reason)),
            _ => Err(Error::Http(status)),
        }
    }
}

/// What an answer says about the account
/// (docs/apis/account-protection.md, "iCloud").
fn classify(status: u16, body: &[u8], retry_after: Option<u64>) -> Answer {
    let ok = (200..300).contains(&status);
    let json: Option<Value> = serde_json::from_slice(body).ok();
    let code = json.as_ref().and_then(|json| number(&json["reasonCode"]));
    // The signs of a locked account. Only refusals are searched: other bodies
    // hold the user's data.
    let locked = !ok && {
        let text = String::from_utf8_lossy(body);
        [
            "-20209",
            "locked for security reasons",
            "tooManyCodesValidated",
            "securityCodeLocked",
        ]
        .iter()
        .any(|sign| text.contains(sign))
    };
    let sign = match status {
        _ if locked => Sign::Stop(Reason::Restricted),
        200..=299 => Sign::Fine,
        421 => Sign::SignInAgain,
        // A 503 stops the account only during a sign-in with the password,
        // which this crate does not do.
        429 | 503 => Sign::Wait(retry_after),
        500..=599 => Sign::ServerError,
        // 403 among them: three in a row stop the account.
        _ => Sign::Unknown,
    };
    Answer {
        sign,
        status: Some(status),
        code,
    }
}

fn number(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

struct Parsed {
    id: String,
    address: Option<String>,
    name: Option<String>,
    services: BTreeMap<String, String>,
    web_access_off: bool,
}

fn parse_account(body: &[u8]) -> Result<Parsed, Error> {
    let json: Value = serde_json::from_slice(body).map_err(|_| Error::Decode)?;
    let info = &json["dsInfo"];
    let text = |key: &str| {
        info[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let id = text("dsid")
        .or_else(|| info["dsid"].as_u64().map(|id| id.to_string()))
        .ok_or(Error::Decode)?;
    let services = json["webservices"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, service)| Some((name.clone(), service["url"].as_str()?.to_owned())))
        .collect();
    Ok(Parsed {
        id,
        address: text("primaryEmail").or_else(|| text("appleId")),
        name: text("fullName"),
        services,
        web_access_off: info["isWebAccessAllowed"].as_bool() == Some(false),
    })
}

fn parse_storage(body: &[u8]) -> Result<Storage, Error> {
    let json: Value = serde_json::from_slice(body).map_err(|_| Error::Decode)?;
    let usage = &json["storageUsageInfo"];
    Ok(Storage {
        used: usage["usedStorageInBytes"].as_u64(),
        total: usage["totalStorageInBytes"].as_u64(),
    })
}

/// The `Cookie` header, with one cookie per name.
fn cookie_header(cookies: &[Cookie]) -> Result<HeaderValue, Error> {
    let line = cookies
        .iter()
        .map(|cookie| (cookie.name.as_str(), cookie.value()))
        .collect::<BTreeMap<_, _>>();
    let mut text = Zeroizing::new(String::new());
    for (name, value) in line {
        if !text.is_empty() {
            text.push_str("; ");
        }
        text.push_str(name);
        text.push('=');
        text.push_str(value);
    }
    let mut header = HeaderValue::from_str(&text).map_err(|_| Error::Decode)?;
    header.set_sensitive(true);
    Ok(header)
}

/// A cookie that an answer sets.
struct Set {
    cookie: Cookie,
    /// It takes the cookie away.
    gone: bool,
}

impl From<&reqwest::cookie::Cookie<'_>> for Set {
    fn from(set: &reqwest::cookie::Cookie<'_>) -> Self {
        let now = SystemTime::now();
        let ends = set
            .max_age()
            .and_then(|age| now.checked_add(age))
            .or_else(|| set.expires());
        let domain = set.domain().map_or_else(
            || "setup.icloud.com".to_owned(),
            |domain| format!(".{}", domain.trim_start_matches('.')),
        );
        let mut cookie = Cookie::new(set.name(), set.value().to_owned(), domain);
        set.path().unwrap_or("/").clone_into(&mut cookie.path);
        cookie.secure = set.secure();
        cookie.http_only = set.http_only();
        cookie.expires = ends
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_secs());
        Self {
            gone: set.value().is_empty() || ends.is_some_and(|at| at <= now),
            cookie,
        }
    }
}

/// Puts what an answer set in place of the cookies of the same name.
fn merge(cookies: &mut Vec<Cookie>, renewed: &mut Vec<Cookie>, set: Vec<Set>) {
    for Set { cookie, gone } in set {
        cookies.retain(|old| old.name != cookie.name);
        renewed.retain(|old| old.name != cookie.name);
        if !gone {
            cookies.push(cookie.clone());
            renewed.push(cookie);
        }
    }
}

#[cfg(test)]
mod tests;
