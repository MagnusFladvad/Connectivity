//! An app in a browser, for a server at home or a device without the app.
//!
//! The app runs here; the browser only shows it, over a WebSocket. Whoever has
//! the key has the app and everything in it, so the server listens only on
//! this computer unless told otherwise, and nothing is served without the key.
//! It speaks plain HTTP: reach it from elsewhere through something that adds
//! HTTPS, and tell it the address that has ([`Options::public`]).

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use dioxus_liveview::{LiveViewPool, interpreter_glue};
use sha2::{Digest, Sha256};

use crate::look::Look;
use crate::{Platform, Program};

/// How to serve an app.
#[derive(Clone, Debug)]
pub struct Options {
    /// Where to listen.
    pub address: SocketAddr,
    /// The address browsers use, if not `address`: `https://drive.example.org`.
    pub public: Option<String>,
    /// The file with the key. It's made the first time.
    pub key_file: PathBuf,
}

struct Server {
    program: Program,
    pool: LiveViewPool,
    key: String,
    cookie: String,
    secure: bool,
}

/// Reads the key, or makes one: 32 random bytes in a file only the user can
/// read.
fn key(file: &Path) -> io::Result<String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    match std::fs::read_to_string(file) {
        Ok(key) if key.trim().len() >= 32 => return Ok(key.trim().to_owned()),
        Ok(_) => return Err(io::Error::other("the key file holds no key")),
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        Err(_) => {}
    }
    let key = hex::encode(rand::random::<[u8; 32]>());
    if let Some(folder) = file.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)?
        .write_all(key.as_bytes())?;
    Ok(key)
}

/// A server that listens and is ready to run.
pub struct Web {
    listener: tokio::net::TcpListener,
    router: Router,
    link: String,
}

impl Web {
    /// Listens for browsers. `extra` holds the app's own routes, such as
    /// downloads; they need the key too.
    pub async fn bind(program: Program, options: &Options, extra: Router) -> io::Result<Self> {
        let key = key(&options.key_file)?;
        let listener = tokio::net::TcpListener::bind(options.address).await?;
        let public = options.public.clone().map_or_else(
            || {
                listener
                    .local_addr()
                    .map(|address| format!("http://{address}"))
            },
            |public| Ok(public.trim_end_matches('/').to_owned()),
        )?;
        let link = format!("{public}/?key={key}");
        let server = Arc::new(Server {
            // Cookies are shared between ports, so each app has its own.
            cookie: format!("{}_key", program.id.replace('.', "_")),
            secure: public.starts_with("https:"),
            program,
            pool: LiveViewPool::new(),
            key,
        });
        let router = Router::new()
            .route("/", get(page))
            .route("/live", get(live))
            .with_state(Arc::clone(&server))
            .merge(extra)
            .layer(middleware::from_fn_with_state(Arc::clone(&server), guard))
            .merge(Router::new().route("/key", post(enter)).with_state(server))
            .layer(middleware::map_response(harden));
        Ok(Self {
            listener,
            router,
            link,
        })
    }

    /// The address with the key: whoever opens it has the app.
    #[must_use]
    pub fn link(&self) -> &str {
        &self.link
    }

    /// Serves until the process ends.
    pub async fn run(self) -> io::Result<()> {
        axum::serve(self.listener, self.router).await
    }
}

impl Server {
    /// Compares digests, so the time it takes tells nothing about the key.
    fn is_key(&self, given: &str) -> bool {
        Sha256::digest(given.as_bytes()) == Sha256::digest(self.key.as_bytes())
    }

    fn has_cookie(&self, headers: &HeaderMap) -> bool {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .any(|(name, value)| name == self.cookie && self.is_key(value))
    }

    /// Lets the browser in, and takes the key out of the address bar.
    fn welcome(&self) -> Response {
        let secure = if self.secure { "; Secure" } else { "" };
        let cookie = format!(
            "{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000{secure}",
            self.cookie, self.key
        );
        ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response()
    }
}

/// Lets only browsers with the key through.
async fn guard(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    let given = request
        .uri()
        .query()
        .and_then(|query| query.split('&').find_map(|pair| pair.strip_prefix("key=")));
    if request.uri().path() == "/" && given.is_some_and(|key| server.is_key(key)) {
        return server.welcome();
    }
    if !server.has_cookie(request.headers()) {
        return (StatusCode::UNAUTHORIZED, key_page(&server.program)).into_response();
    }
    if !is_same_site(request.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

/// Another site's page can't use the cookie (it's `SameSite=Strict`), and this
/// is the second lock on that door.
fn is_same_site(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    let origin = origin.to_str().ok().and_then(|o| o.split_once("://"));
    matches!((origin, host), (Some((_, origin)), Some(host)) if origin == host)
}

#[derive(serde::Deserialize)]
struct Given {
    key: String,
}

async fn enter(State(server): State<Arc<Server>>, Form(given): Form<Given>) -> Response {
    if server.is_key(given.key.trim()) {
        server.welcome()
    } else {
        (StatusCode::UNAUTHORIZED, key_page(&server.program)).into_response()
    }
}

/// The page for a browser without the key.
fn key_page(program: &Program) -> Html<String> {
    let title = program.title;
    document(
        program,
        "",
        &format!(
            "<main class=\"page\"><h1>{title}</h1>\
             <form class=\"card strong\" method=\"post\" action=\"/key\" style=\"max-width: 32rem\">\
             <div class=\"field\"><label for=\"key\">Key</label>\
             <input class=\"input\" id=\"key\" name=\"key\" type=\"password\" \
             autocomplete=\"current-password\" required aria-describedby=\"about\"></div>\
             <p id=\"about\" class=\"quiet\">The key is at the end of the link that the app shows \
             when it starts.</p>\
             <div class=\"buttons\"><button class=\"button primary\">Open</button></div>\
             </form></main>"
        ),
    )
}

fn document(program: &Program, nonce: &str, body: &str) -> Html<String> {
    let look = Look::read().attribute();
    let title = program.title;
    Html(format!(
        "<!DOCTYPE html><html lang=\"en\"{look}><head><title>{title}</title><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <style nonce=\"{nonce}\">{}</style></head><body>{body}</body></html>",
        program.css
    ))
}

async fn page(State(server): State<Arc<Server>>) -> Response {
    let nonce = hex::encode(rand::random::<[u8; 16]>());
    let glue =
        interpreter_glue("/live").replace("<script>", &format!("<script nonce=\"{nonce}\">"));
    // Dioxus would send the whole content of a chosen file along with the
    // event, which stops the page for a large one. An app reads the files
    // itself.
    let body = format!(
        "<div id=\"main\"></div><script nonce=\"{nonce}\">\
         for (const name of ['input', 'change']) {{ window.addEventListener(name, (event) => {{ \
         if (event.target.type === 'file') {{ event.stopPropagation(); }} }}, true); }}\
         </script>{glue}"
    );
    // Dioxus needs `unsafe-eval` for what it asks the page, such as moving the
    // focus. Scripts in the page itself need the nonce.
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}' 'unsafe-eval'; style-src 'unsafe-inline'; \
         img-src 'self' data: blob:; media-src 'self'; connect-src 'self'; form-action 'self'; \
         frame-src 'self'; frame-ancestors 'self'; base-uri 'none'"
    );
    let mut response = document(&server.program, &nonce, &body).into_response();
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        response
            .headers_mut()
            .insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    response
}

async fn live(State(server): State<Arc<Server>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| async move {
        let program = server.program.clone();
        let _ = server
            .pool
            .launch_virtualdom(dioxus_liveview::axum_socket(socket), move || {
                program.start(Platform::Web)
            })
            .await;
    })
}

/// Headers every answer gets.
async fn harden(mut response: Response) -> Response {
    let headers = response.headers_mut();
    let defaults = [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; \
             frame-ancestors 'self'; base-uri 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    for (name, value) in defaults {
        headers
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    }
    response
}
