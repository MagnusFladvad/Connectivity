//! Login, sessions and account keys.

use rand::RngCore;
use serde_json::{Value, json};

use crate::request::{Reply, Req, error, ok, string};
use crate::state::{Session, State};

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            write!(out, "{b:02x}").expect("writing to a String can't fail");
            out
        })
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buf);
    hex(&buf)
}

/// `GET auth/v4/sessions/forks`: a browser sign-in starts.
pub(crate) fn fork_init(state: &mut State) -> Reply {
    let selector = random_hex(16);
    let user_code = random_hex(4).to_uppercase();
    state
        .forks
        .insert(selector.clone(), (user_code.clone(), None));
    ok(json!({ "Selector": selector, "UserCode": user_code }))
}

/// `GET auth/v4/sessions/forks/{selector}`: 422 until approved, then the
/// session, once.
pub(crate) fn fork_status(state: &mut State, selector: &str) -> Reply {
    match state.forks.get(selector) {
        None => error(404, 2501, "Unknown fork"),
        Some((_, None)) => error(422, 9203, "Session fork not ready"),
        Some((_, Some(_))) => {
            let (_, session) = state.forks.remove(selector).expect("just found");
            ok(session.expect("approved"))
        }
    }
}

/// Approves the sign-in shown with `user_code`, as the browser page does.
pub(crate) fn fork_approve(state: &mut State, user_code: &str, payload: String) -> bool {
    let Some(selector) = state
        .forks
        .iter()
        .find(|(_, (code, _))| code == user_code)
        .map(|(selector, _)| selector.clone())
    else {
        return false;
    };
    let (uid, access, refresh) = new_session(state);
    let session = json!({
        "UID": uid,
        "AccessToken": access,
        "RefreshToken": refresh,
        "Payload": payload,
    });
    if let Some(fork) = state.forks.get_mut(&selector) {
        fork.1 = Some(session);
    }
    true
}

/// Creates a session; returns (uid, access token, refresh token).
pub(crate) fn new_session(state: &mut State) -> (String, String, String) {
    let uid = random_hex(16);
    let access = random_hex(16);
    let refresh = random_hex(16);
    state.sessions.insert(
        uid.clone(),
        Session {
            access_token: access.clone(),
            refresh_token: refresh.clone(),
        },
    );
    (uid, access, refresh)
}

/// `POST auth/v4/refresh`: rotates both tokens.
pub(crate) fn refresh(state: &mut State, req: &Req) -> Reply {
    let Some(uid) = req.header("x-pm-uid").map(str::to_owned) else {
        return error(422, 2001, "x-pm-uid header is required");
    };
    // Desktop clients send the expired access token along (Proton's account SDK).
    if !req
        .header("authorization")
        .is_some_and(|a| a.starts_with("Bearer "))
    {
        return error(
            422,
            2001,
            "Authorization header with the old access token is required",
        );
    }
    if req
        .json
        .as_ref()
        .and_then(|b| b.get("RedirectURI"))
        .and_then(Value::as_str)
        != Some("https://proton.me")
    {
        return error(422, 2001, "RedirectURI must be https://proton.me");
    }
    let body = match req.json() {
        Ok(body) => body,
        Err(reply) => return reply,
    };
    if body.get("ResponseType").and_then(Value::as_str) != Some("token")
        || body.get("GrantType").and_then(Value::as_str) != Some("refresh_token")
    {
        return error(
            422,
            2001,
            "ResponseType must be token and GrantType refresh_token",
        );
    }
    let token = match string(body, "RefreshToken") {
        Ok(token) => token,
        Err(reply) => return reply,
    };
    let Some(session) = state.sessions.get_mut(&uid) else {
        return error(422, 10013, "Invalid refresh token");
    };
    if session.refresh_token != token {
        return error(422, 10013, "Invalid refresh token");
    }
    session.access_token = random_hex(16);
    session.refresh_token = random_hex(16);
    ok(json!({
        "UID": uid,
        "AccessToken": session.access_token,
        "RefreshToken": session.refresh_token,
        "TokenType": "Bearer",
        "Scopes": ["full", "drive"],
    }))
}

/// Checks `x-pm-uid` and the bearer token; returns the session UID.
pub(crate) fn check_session(state: &State, req: &Req) -> Result<String, Reply> {
    let unauthorized = || error(401, 401, "Invalid access token");
    let uid = req.header("x-pm-uid").ok_or_else(unauthorized)?;
    let token = req
        .header("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        .ok_or_else(unauthorized)?;
    match state.sessions.get(uid) {
        Some(session) if session.access_token == token => Ok(uid.to_owned()),
        _ => Err(unauthorized()),
    }
}

/// `DELETE auth/v4`.
pub(crate) fn logout(state: &mut State, uid: &str) -> Reply {
    state.sessions.remove(uid);
    ok(json!({}))
}

/// `GET core/v4/users`.
pub(crate) fn user(state: &State) -> Reply {
    // With the space numbers Proton's own apps read: one pool, Drive's share
    // of it in `ProductUsedSpace`.
    let mut user = state.account.user.clone();
    user["UsedSpace"] = json!(state.used_space);
    user["MaxSpace"] = json!(state.max_space);
    user["ProductUsedSpace"] = json!({
        "Drive": state.used_space, "Mail": 0, "Calendar": 0, "Contact": 0, "Pass": 0
    });
    ok(json!({ "User": user }))
}

/// `GET core/v4/addresses`.
pub(crate) fn addresses(state: &State) -> Reply {
    ok(json!({ "Addresses": state.account.addresses, "Total": 1 }))
}

/// `GET core/v4/keys/all?Email=…`.
pub(crate) fn public_keys(state: &State, req: &Req) -> Reply {
    let Some(email) = req.query.get("Email") else {
        return error(422, 2001, "Email is required");
    };
    let keys = state
        .account
        .public_keys
        .get(email)
        .cloned()
        .unwrap_or_else(|| json!([]));
    ok(json!({
        "Address": { "Keys": keys, "SignedKeyList": null },
        "CatchAll": null,
        "Unverified": null,
        "Warnings": [],
        "ProtonMX": true,
        "IsProton": 1,
    }))
}
