//! Calls a service with the login that the browser holds.
//!
//! Prints statuses, key names and counts, never values, cookies, addresses or
//! names. Ends the program at the first sign of a block.

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::{redirect::Policy, Url};
use rookie::enums::Cookie;
use serde_json::{json, Value};
use std::{thread::sleep, time::Duration};

const PAUSE: Duration = Duration::from_secs(2);
const NAME: &str = "Connectivity/0.1";

/// Key names and value types, to a small depth. Keys that could be personal
/// data (anything but plain words) are replaced.
pub fn shape(v: &Value, depth: u8) -> Value {
    match v {
        Value::Object(m) if depth == 0 => json!(format!("object({})", m.len())),
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| {
                // Single letters are the initials of contacts.
                let word = k.strip_prefix('@').unwrap_or(k);
                let plain = (2..40).contains(&word.len())
                    && word
                        .chars()
                        .all(|c| c.is_ascii_alphabetic() || c == '_' || c == '.');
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

/// The browser's cookies for one site, and nothing of other sites.
pub fn login(site: &str) -> Result<Vec<Cookie>, String> {
    // The error can hold a path with the user's name, so only say that it failed.
    let all = rookie::brave(Some(vec![site.to_string()])).map_err(|_| "could not be read")?;
    let end = format!(".{site}");
    Ok(all
        .into_iter()
        .filter(|c| c.domain == site || c.domain.ends_with(&end))
        .collect())
}

pub struct Caller {
    http: Client,
    cookies: Vec<Cookie>,
    origin: &'static str,
    /// Hosts end with one of these, or nothing is sent.
    site: &'static str,
}

impl Caller {
    pub fn new(cookies: Vec<Cookie>, site: &'static str, origin: &'static str) -> Self {
        let http = Client::builder()
            .user_agent(NAME)
            .timeout(Duration::from_secs(30))
            // A redirect could lead to a sign-in page, or to another site.
            .redirect(Policy::none())
            .build()
            .expect("client");
        Self {
            http,
            cookies,
            origin,
            site,
        }
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.http.get(url)
    }

    pub fn post(&self, url: &str, body: String) -> RequestBuilder {
        self.http
            .post(url)
            .header("content-type", "text/plain")
            .body(body)
    }

    /// Sends a request with the cookies that belong to its address, as the
    /// browser would, and says what came back.
    pub fn send(&mut self, what: &str, request: RequestBuilder) -> Option<Response> {
        sleep(PAUSE);
        let mut request = request.build().expect("a request");
        let url = request.url().clone();
        let host = url.host_str().unwrap_or_default().to_string();
        let ours = host == self.site || host.ends_with(&format!(".{}", self.site));
        assert!(ours && url.scheme() == "https", "only to the service");
        let line = self
            .cookies
            .iter()
            .filter(|c| belongs(c, &host, url.path()))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        let headers = request.headers_mut();
        headers.insert("origin", self.origin.parse().expect("an origin"));
        headers.insert(
            "referer",
            format!("{}/", self.origin).parse().expect("a page"),
        );
        if !line.is_empty() {
            let mut line: reqwest::header::HeaderValue = line.parse().ok()?;
            line.set_sensitive(true);
            headers.insert("cookie", line);
        }
        let answer = match self.http.execute(request) {
            Ok(answer) => answer,
            Err(error) => {
                println!("{what}: no answer ({})", error.without_url());
                return None;
            }
        };
        let status = answer.status().as_u16();
        let renewed = self.keep(&answer, &host);
        let kind = answer.headers().get("content-type");
        let kind = kind.and_then(|k| k.to_str().ok()).unwrap_or("no type");
        println!("{what}: {status}, {kind}, {renewed} cookies set");
        if let Some(to) = target(&answer) {
            println!("  sent on to {}", to.host_str().unwrap_or("nowhere"));
        }
        if matches!(status, 421 | 429 | 503) {
            println!("Stopped: {status} may be a block or an ended session.");
            std::process::exit(2);
        }
        Some(answer)
    }

    /// Sends a request and shows the shape of a JSON answer.
    pub fn json(&mut self, what: &str, request: RequestBuilder) -> Option<Value> {
        let answer = self.send(what, request)?;
        let status = answer.status();
        let body: Option<Value> = answer.json().ok();
        let shown = body
            .as_ref()
            .map_or("not JSON".into(), |b| shape(b, 3).to_string());
        println!("  {shown}");
        // The service's own word for what is wrong, such as "accessDenied".
        let code = body.as_ref().and_then(|b| b["error"]["code"].as_str());
        if let Some(code) = code.filter(|c| c.len() < 60 && !c.contains(['@', ' '])) {
            println!("  code {code}");
        }
        if status.as_u16() == 403 {
            println!("Stopped: 403 may be a block.");
            std::process::exit(2);
        }
        body.filter(|_| status.is_success())
    }

    /// Cookies are renewed for this run only, never in the browser.
    fn keep(&mut self, answer: &Response, host: &str) -> usize {
        let mut count = 0;
        for c in answer.cookies() {
            count += 1;
            let domain = c
                .domain()
                .map_or(host.into(), |d| format!(".{}", d.trim_start_matches('.')));
            self.cookies
                .retain(|old| old.name != c.name() || old.domain != domain);
            self.cookies.push(Cookie {
                domain,
                path: c.path().unwrap_or("/").into(),
                secure: true,
                expires: None,
                name: c.name().into(),
                value: c.value().into(),
                http_only: true,
                same_site: 0,
            });
        }
        count
    }
}

pub fn target(answer: &Response) -> Option<Url> {
    let to = answer.headers().get("location")?.to_str().ok()?;
    answer.url().join(to).ok()
}

fn belongs(c: &Cookie, host: &str, path: &str) -> bool {
    let domain = c.domain.trim_start_matches('.');
    let site = host == domain || (c.domain.starts_with('.') && host.ends_with(&c.domain));
    let folder = c.path.trim_end_matches('/');
    site && (path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(domain: &str, path: &str) -> Cookie {
        Cookie {
            domain: domain.into(),
            path: path.into(),
            secure: true,
            expires: None,
            name: "name".into(),
            value: "value".into(),
            http_only: true,
            same_site: 0,
        }
    }

    #[test]
    fn a_cookie_goes_only_where_the_browser_would_send_it() {
        let all = cookie(".google.com", "/");
        assert!(belongs(&all, "drive.google.com", "/drive"));
        assert!(belongs(&all, "google.com", "/"));
        assert!(!belongs(&all, "notgoogle.com", "/"));
        let one = cookie("calendar.google.com", "/calendar");
        assert!(belongs(&one, "calendar.google.com", "/calendar/u/1"));
        assert!(!belongs(&one, "calendar.google.com", "/calendars"));
        assert!(!belongs(&one, "drive.google.com", "/calendar"));
        assert!(!belongs(&one, "a.calendar.google.com", "/calendar"));
    }

    #[test]
    fn names_and_addresses_are_not_shown() {
        let answer = json!({"someone@example.com": 1, "1234": 2, "@odata.nextLink": "x"});
        let wanted = json!({"@odata.nextLink": "string", "{id}": "number"});
        assert_eq!(shape(&answer, 1), wanted);
    }
}
