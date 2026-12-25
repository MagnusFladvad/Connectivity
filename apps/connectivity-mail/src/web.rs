//! Downloads and uploads of the web page. `app-ui` lets only browsers with the
//! key through to them.

use app_ui::files::inside;
use app_ui::web::with_name;
use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use bytes::Bytes;

use crate::{Backend, FileId, Problem, desk, html};

/// The largest file that is taken from a browser. Mail services take less, and
/// say so in words.
const LARGEST: usize = 30_000_000;

/// The routes. They work for the same accounts as `backend`.
pub fn routes(backend: Backend) -> Router {
    Router::new()
        .route("/file", get(file))
        .route("/mail", get(mail))
        .route("/receive/{folder}", post(receive))
        .layer(DefaultBodyLimit::max(LARGEST))
        .with_state(backend)
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Gone => StatusCode::NOT_FOUND,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            _ => StatusCode::BAD_GATEWAY,
        };
        (status, self.to_string()).into_response()
    }
}

#[derive(serde::Deserialize)]
struct Asked {
    mail: String,
    #[serde(default)]
    file: String,
    #[serde(default)]
    show: Option<String>,
    #[serde(default)]
    headers: Option<String>,
}

/// The kind of content that a browser may show in the page's own place: from
/// the content itself, because the sender chose the name.
#[must_use]
pub fn showable(content: &[u8]) -> Option<&'static str> {
    if content.starts_with(b"%PDF-") {
        return Some("application/pdf");
    }
    html::picture_type(content)
}

/// `/file?mail=id:…&file=…` downloads a file of a mail, or shows it with
/// `show`, if it is safe to.
async fn file(
    State(backend): State<Backend>,
    Query(asked): Query<Asked>,
) -> Result<Response, Problem> {
    let ready = backend.ready().await?;
    let (account, id) = ready.hub.find_mail(&asked.mail).await?;
    let service = ready.hub.mail(&account.id).await?;
    let files = service.read(&id).await?.files;
    let wanted = FileId(asked.file);
    let about = files.into_iter().find(|file| file.id == wanted);
    let about = about.ok_or(Problem::Gone)?;
    let content = service.file(&id, &about.id).await?;
    let show = showable(&content).filter(|_| asked.show.is_some());
    let kind = show.unwrap_or("application/octet-stream");
    let body = Body::from(content);
    Ok(with_name(&about.name, kind, show.is_some(), body))
}

/// `/mail?mail=id:…` downloads a whole mail, or only its headers.
async fn mail(
    State(backend): State<Backend>,
    Query(asked): Query<Asked>,
) -> Result<Response, Problem> {
    let ready = backend.ready().await?;
    let (account, id) = ready.hub.find_mail(&asked.mail).await?;
    let service = ready.hub.mail(&account.id).await?;
    let open = service.read(&id).await?;
    let (ending, content) = if asked.headers.is_some() {
        ("txt", open.header.clone())
    } else {
        ("eml", service.whole(&id).await?)
    };
    let name = desk::file_name(&open, ending);
    let body = Body::from(content);
    Ok(with_name(&name, "application/octet-stream", false, body))
}

#[derive(serde::Deserialize)]
struct Received {
    path: String,
}

/// Takes one file from the page, into a folder the page made for it.
async fn receive(
    State(backend): State<Backend>,
    Path(folder): Path<String>,
    Query(Received { path }): Query<Received>,
    content: Bytes,
) -> Result<StatusCode, Problem> {
    let folder = backend.received(&folder).ok_or(Problem::Gone)?;
    let path = inside(folder.path(), &path).ok_or(Problem::Gone)?;
    tokio::fs::write(&path, content).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_cannot_run_is_shown_in_a_browser() {
        assert_eq!(showable(b"%PDF-1.7"), Some("application/pdf"));
        assert_eq!(showable(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(showable(b"<html><script>"), None);
        assert_eq!(showable(b"<svg onload='x'>"), None);
    }
}
