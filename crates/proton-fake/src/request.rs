//! Incoming requests, replies, and field checks against Proton's schema.

use std::collections::HashMap;

use serde_json::{Value, json};

/// A request the fake received, for tests to inspect.
#[derive(Clone, Debug)]
pub struct Recorded {
    /// HTTP method.
    pub method: String,
    /// Path without the leading slash, e.g. `drive/v2/volumes/volume-1/links`.
    pub path: String,
    /// Query string, without `?`.
    pub query: String,
    /// `x-pm-appversion`, if sent.
    pub app_version: Option<String>,
    /// `x-pm-uid`, if sent.
    pub uid: Option<String>,
    /// Whether an `Authorization: Bearer` header was sent.
    pub bearer: bool,
    /// JSON body, if it was JSON.
    pub json: Option<Value>,
    /// Multipart field names, if it was multipart.
    pub parts: Vec<String>,
}

/// A parsed request as the routes see it.
pub(crate) struct Req {
    pub method: String,
    pub segments: Vec<String>,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub json: Option<Value>,
}

impl Req {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    /// The JSON body, or a 400 reply.
    pub fn json(&self) -> Result<&Value, Reply> {
        self.json
            .as_ref()
            .ok_or_else(|| error(400, 2001, "body must be JSON"))
    }
}

/// What a route answers.
pub(crate) enum Reply {
    Json {
        status: u16,
        body: Value,
        headers: Vec<(&'static str, String)>,
    },
    Bytes {
        status: u16,
        body: Vec<u8>,
    },
}

/// Success with `Code: 1000`.
pub(crate) fn ok(mut body: Value) -> Reply {
    body["Code"] = json!(1000);
    Reply::Json {
        status: 200,
        body,
        headers: Vec::new(),
    }
}

/// A per-link outcome: the link and `Ok` or (code, message).
pub(crate) type LinkOutcome = (String, Result<(), (i64, String)>);

/// Per-link results with `Code: 1001`.
pub(crate) fn ok_many(responses: Vec<LinkOutcome>) -> Reply {
    let responses: Vec<Value> = responses
        .into_iter()
        .map(|(link, result)| {
            let response = match result {
                Ok(()) => json!({ "Code": 1000 }),
                Err((code, message)) => json!({ "Code": code, "Error": message, "Details": {} }),
            };
            json!({ "LinkID": link, "Response": response })
        })
        .collect();
    Reply::Json {
        status: 200,
        body: json!({ "Code": 1001, "Responses": responses }),
        headers: Vec::new(),
    }
}

/// A Proton error.
pub(crate) fn error(status: u16, code: i64, message: &str) -> Reply {
    Reply::Json {
        status,
        body: json!({ "Code": code, "Error": message, "Details": {} }),
        headers: Vec::new(),
    }
}

/// A Proton error with `Details`.
pub(crate) fn error_with(status: u16, code: i64, message: &str, details: Value) -> Reply {
    Reply::Json {
        status,
        body: json!({ "Code": code, "Error": message, "Details": details }),
        headers: Vec::new(),
    }
}

/// A required string field (Proton answers 422 / 2001 for bad input).
pub(crate) fn string(body: &Value, field: &str) -> Result<String, Reply> {
    match body.get(field) {
        Some(Value::String(s)) if !s.is_empty() => Ok(s.clone()),
        Some(Value::String(_)) => Err(error(422, 2001, &format!("{field} must not be empty"))),
        Some(_) => Err(error(422, 2001, &format!("{field} must be a string"))),
        None => Err(error(422, 2001, &format!("{field} is required"))),
    }
}

/// A field that must be present and be a string or `null`.
pub(crate) fn nullable_string(body: &Value, field: &str) -> Result<Option<String>, Reply> {
    match body.get(field) {
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Null) => Ok(None),
        Some(_) => Err(error(
            422,
            2001,
            &format!("{field} must be a string or null"),
        )),
        None => Err(error(422, 2001, &format!("{field} is required"))),
    }
}

/// An optional field that, if present, is a string or `null`.
pub(crate) fn optional_string(body: &Value, field: &str) -> Result<Option<String>, Reply> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(error(422, 2001, &format!("{field} must be a string"))),
    }
}

/// A required array of strings.
pub(crate) fn strings(body: &Value, field: &str) -> Result<Vec<String>, Reply> {
    let Some(Value::Array(items)) = body.get(field) else {
        return Err(error(422, 2001, &format!("{field} must be an array")));
    };
    items
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| error(422, 2001, &format!("{field} must contain strings")))
        })
        .collect()
}

/// A required boolean field.
pub(crate) fn boolean(body: &Value, field: &str) -> Result<bool, Reply> {
    body.get(field)
        .and_then(Value::as_bool)
        .ok_or_else(|| error(422, 2001, &format!("{field} must be a boolean")))
}

/// Checks that a hash is lowercase hex, as Proton's `HexBinaryString`.
pub(crate) fn hex_hash(body: &Value, field: &str) -> Result<String, Reply> {
    let hash = string(body, field)?;
    if hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(hash)
    } else {
        Err(error(
            422,
            2001,
            &format!("{field} must be 64 lowercase hex characters"),
        ))
    }
}
