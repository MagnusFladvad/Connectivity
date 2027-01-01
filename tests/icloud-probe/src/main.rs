//! Checks what our own Rust code can read from iCloud with the browser's login.
//!
//! Only reads. Prints statuses, key names and counts, never values, cookies,
//! addresses or names. Stops at the first sign of a block.
//!
//! `icloud-probe signed-out` calls without any login.
//! `icloud-probe cookies` lists the names of Apple's cookies in Brave, without calling.
//! `icloud-probe read <browser>` reads each service once.

use reqwest::blocking::{Client, Response};
use serde_json::{json, Value};
use std::{collections::BTreeMap, thread::sleep, time::Duration};

const SETUP: &str = "https://setup.icloud.com/setup/ws/1";
const PAUSE: Duration = Duration::from_secs(2);
const NAME: &str = "Connectivity/0.1";

type Cookies = BTreeMap<String, String>;

/// Key names and value types, to a small depth. Keys that could be personal
/// data (anything but plain words) are replaced.
fn shape(v: &Value, depth: u8) -> Value {
    match v {
        Value::Object(m) if depth == 0 => json!(format!("object({})", m.len())),
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| {
                // Single letters are the initials of contacts.
                let plain = (2..40).contains(&k.len())
                    && k.chars().all(|c| c.is_ascii_alphabetic() || c == '_');
                (
                    if plain { k.clone() } else { "{id}".into() },
                    shape(v, depth - 1),
                )
            })
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(a) => match a.first() {
            Some(f) if depth > 0 => json!([format!("{} items", a.len()), shape(f, depth - 1)]),
            _ => json!(format!("{} items", a.len())),
        },
        Value::String(_) => json!("string"),
        Value::Number(_) => json!("number"),
        Value::Bool(_) => json!("bool"),
        Value::Null => json!("null"),
    }
}

fn keep(cookies: &mut Cookies, r: &Response) -> usize {
    let mut n = 0;
    for c in r.cookies() {
        n += 1;
        cookies.insert(c.name().into(), c.value().into());
    }
    n
}

struct Caller {
    http: Client,
    cookies: Cookies,
    dsid: String,
}

impl Caller {
    fn call(
        &mut self,
        what: &str,
        post: Option<Value>,
        url: &str,
        query: &[(&str, &str)],
    ) -> Option<Value> {
        sleep(PAUSE);
        let mut r = match post {
            Some(b) => self
                .http
                .post(url)
                .header("content-type", "text/plain")
                .body(if b.is_null() {
                    String::new()
                } else {
                    b.to_string()
                }),
            None => self.http.get(url),
        }
        .header("origin", "https://www.icloud.com")
        .header("referer", "https://www.icloud.com/")
        .query(query);
        if !self.dsid.is_empty() {
            r = r.query(&[("dsid", self.dsid.as_str())]);
        }
        if !self.cookies.is_empty() {
            let line = self
                .cookies
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
            r = r.header("cookie", line);
        }
        let r = match r.send() {
            Ok(r) => r,
            Err(e) => {
                println!("{what}: no answer ({})", e.without_url());
                return None;
            }
        };
        let status = r.status().as_u16();
        let renewed = keep(&mut self.cookies, &r);
        let body: Option<Value> = r.json().ok();
        println!("{what}: {status}, {renewed} cookies set");
        println!(
            "  {}",
            body.as_ref()
                .map_or("not JSON".into(), |b| shape(b, 3).to_string())
        );
        // Apple's own fixed words, such as "Missing X-APPLE-WEBAUTH-TOKEN cookie".
        if let Some(b) = body.as_ref().filter(|_| status == 421) {
            println!("  reason {} {}", b["reasonCode"], b["error"]);
        }
        if matches!(status, 403 | 421 | 429 | 503) {
            println!("Stopped: {status} may be a block or an ended session.");
            std::process::exit(2);
        }
        body.filter(|_| status < 400)
    }
}

fn caller(cookies: Cookies) -> Caller {
    let http = Client::builder()
        .user_agent(NAME)
        .timeout(Duration::from_secs(30))
        .build()
        .expect("client");
    Caller {
        http,
        cookies,
        dsid: String::new(),
    }
}

fn browser(name: &str) -> Result<Vec<(String, String, bool)>, String> {
    let only = Some(vec!["icloud.com".to_string()]);
    let found = match name {
        "brave" => rookie::brave(only),
        _ => return Err("unknown browser".into()),
    };
    // The error can hold a path with the user's name, so only say that it failed.
    found
        .map(|c| {
            c.into_iter()
                .map(|c| (c.name, c.value, c.expires.is_some()))
                .collect()
        })
        .map_err(|_| "could not be read".into())
}

fn read(name: &str) {
    let cookies: Cookies = match browser(name) {
        Ok(c) => c.into_iter().map(|(n, v, _)| (n, v)).collect(),
        Err(e) => return println!("{name}: {e}"),
    };
    println!("{name}: {} iCloud cookies", cookies.len());
    if !cookies.contains_key("X-APPLE-WEBAUTH-TOKEN") {
        return println!("No sign-in found, so nothing was called.");
    }
    let mut c = caller(cookies);
    let Some(me) = c.call(
        "session",
        Some(Value::Null),
        &format!("{SETUP}/validate"),
        &[],
    ) else {
        return;
    };
    c.dsid = me["dsInfo"]["dsid"].as_str().unwrap_or_default().into();
    let at = |s: &str| me["webservices"][s]["url"].as_str().map(str::to_string);
    for (k, v) in me["webservices"].as_object().into_iter().flatten() {
        println!(
            "  service {k}: {} pcsRequired={}",
            v["status"], v["pcsRequired"]
        );
    }

    c.call(
        "storage",
        Some(Value::Null),
        &format!("{SETUP}/storageUsageInfo"),
        &[],
    );
    if let Some(u) = at("drivews") {
        let root =
            json!([{"drivewsid": "FOLDER::com.apple.CloudDocs::root", "partialData": false}]);
        c.call(
            "drive root",
            Some(root),
            &format!("{u}/retrieveItemDetailsInFolders"),
            &[],
        );
    }
    if let Some(u) = at("calendar") {
        c.call(
            "calendar list",
            None,
            &format!("{u}/ca/allcollections/"),
            &[
                ("lang", "en-us"),
                ("usertz", "UTC"),
                ("startDate", "1990-01-01"),
                ("endDate", "1990-01-02"),
            ],
        );
    }
    if let Some(u) = at("contacts") {
        c.call(
            "contacts",
            None,
            &format!("{u}/co/startup"),
            &[
                ("clientVersion", "2.1"),
                ("locale", "en_US"),
                ("order", "last,first"),
            ],
        );
    }
    if let Some(u) = at("ckdatabasews") {
        for container in [
            "com.apple.photos.cloud",
            "com.apple.notes",
            "com.apple.reminders",
        ] {
            let base = format!("{u}/database/1/{container}/production/private");
            c.call(
                container,
                Some(json!({})),
                &format!("{base}/zones/list"),
                &[("remapEnums", "true"), ("getCurrentSyncToken", "true")],
            );
        }
    }
    // One record per app, asking only for its date, so no title or text is fetched.
    if let Some(u) = at("ckdatabasews") {
        for (container, zone) in [
            ("com.apple.notes", "Notes"),
            ("com.apple.reminders", "Reminders"),
        ] {
            let ask = json!({"zones": [{"zoneID": {"zoneName": zone}, "desiredKeys": ["ModificationDate"], "resultsLimit": 1}]});
            let url = format!("{u}/database/1/{container}/production/private/changes/zone");
            c.call(
                &format!("{zone}, one record"),
                Some(ask),
                &url,
                &[("remapEnums", "true")],
            );
        }
    }
    if let Some(u) = at("mccgateway") {
        c.call(
            "mail quota",
            None,
            &format!("{u}/mailis/v1/mail/quota"),
            &[],
        );
        // Folder identifiers and counts, without their names.
        let ask = json!({
            "domain": "mailbox", "includeLabels": true, "properties": ["identifier", "messageCount"],
            "predicate": {"type": "eq", "expression": {"type": "property", "property": "isMboxDeleted"}, "value": false},
        });
        c.call(
            "mail folders",
            Some(ask),
            &format!("{u}/mailws2/v1/geqs/query"),
            &[],
        );
    }
    // Find Devices: expects 450, the normal answer when it wants the password.
    // `shouldLocate` is off, so no device is asked where it is.
    if let Some(u) = at("findme") {
        let ask = json!({"clientContext": {
            "appName": "iCloud Find (Web)", "appVersion": "2.0", "timezone": "UTC", "inactiveTime": 0,
            "apiVersion": "3.0", "fmly": false, "shouldLocate": false, "selectedDevice": "all",
        }});
        c.call(
            "find devices",
            Some(ask),
            &format!("{u}/fmipservice/client/web/initClient"),
            &[],
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["signed-out"] => {
            caller(Cookies::new()).call(
                "signed out",
                Some(Value::Null),
                &format!("{SETUP}/validate"),
                &[],
            );
        }
        ["cookies"] => {
            for b in ["brave"] {
                match browser(b) {
                    Ok(c) => {
                        println!("{b}: {} iCloud cookies", c.len());
                        for (n, v, lasting) in c {
                            println!(
                                "  {n}: {} lasting={lasting}",
                                if v.is_empty() { "empty" } else { "readable" }
                            );
                        }
                    }
                    Err(e) => println!("{b}: {e}"),
                }
            }
        }
        ["read", name] => read(name),
        _ => println!("signed-out | cookies | read <browser>"),
    }
}
