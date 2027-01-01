//! Downloads and uploads of the web page. `app-ui` lets only browsers with the
//! key through to them.

use std::fmt::Write;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures_util::{StreamExt, stream};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

use crate::backend::{Backend, inside};
use crate::files::local_name;
use crate::preview::Preview;
use crate::{Place, Problem};

/// The routes. They work for the same accounts and transfers as `backend`.
pub fn routes(backend: Backend) -> Router {
    Router::new()
        .route("/file", get(file))
        .route("/receive/{folder}", post(receive))
        .with_state(backend)
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Gone => StatusCode::NOT_FOUND,
            _ => StatusCode::BAD_GATEWAY,
        };
        (status, self.to_string()).into_response()
    }
}

/// `/file?item=id:…` downloads an item. Several `item`s, or a folder, come as
/// a ZIP file. `version=…` asks for an older version, and `show` for something
/// to look at instead of to save.
async fn file(
    State(backend): State<Backend>,
    Query(asked): Query<Vec<(String, String)>>,
) -> Result<Response, Problem> {
    let ready = backend.ready().await?;
    let mut places = Vec::new();
    for (_, id) in asked.iter().filter(|(name, _)| name == "item") {
        places.push(ready.hub.place(id).await?);
    }
    let value = |wanted: &str| asked.iter().find(|(name, _)| name == wanted);
    if places.len() == 1 && !places[0].item.is_folder() {
        let version = value("version").map(|(_, version)| version.clone());
        return Ok(one(places.remove(0), version, value("show").is_some()));
    }
    let name = match places.as_slice() {
        [] => return Err(Problem::Gone),
        [folder] => format!("{}.zip", folder.item.name),
        _ => "Drive.zip".to_owned(),
    };
    let items = places
        .into_iter()
        .map(|place| (place.account.id, place.item));
    let packed = ready.pack(items.collect()).await?;
    let packed = tokio::fs::File::from_std(packed);
    let body = Body::from_stream(ReaderStream::new(packed));
    Ok(with_name(&name, "application/zip", false, body))
}

/// One file, as it comes from the service. If something is wrong with it, the
/// connection breaks, so that the browser doesn't take it for whole.
fn one(place: Place, version: Option<String>, show: bool) -> Response {
    let Place { files, item, .. } = place;
    let media_type = Preview::of(&item).map(Preview::media_type);
    let name = item.name.clone();
    let (mut to, from) = tokio::io::duplex(256 * 1024);
    let download =
        tokio::spawn(async move { files.download(&item.id, version.as_deref(), &mut to).await });
    let end = stream::once(download).filter_map(|ended| async {
        match ended {
            Ok(Ok(())) => None,
            Ok(Err(problem)) => Some(Err(std::io::Error::other(problem))),
            Err(error) => Some(Err(std::io::Error::other(error))),
        }
    });
    let body = Body::from_stream(ReaderStream::new(from).chain(end));
    match media_type {
        Some(media_type) if show => with_name(&name, media_type, true, body),
        _ => with_name(&name, "application/octet-stream", false, body),
    }
}

/// A text for an address: everything unusual as `%XX`.
pub(crate) fn encoded(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

fn with_name(name: &str, media_type: &'static str, show: bool, body: Body) -> Response {
    let name = local_name(name);
    let encoded = encoded(&name);
    let how = if show { "inline" } else { "attachment" };
    let how = HeaderValue::from_str(&format!("{how}; filename*=UTF-8''{encoded}"))
        .unwrap_or(HeaderValue::from_static("attachment"));
    let kind = HeaderValue::from_static(media_type);
    let mut response = (
        [
            (header::CONTENT_TYPE, kind),
            (header::CONTENT_DISPOSITION, how),
        ],
        body,
    )
        .into_response();
    // A drawing may have a script in it, which must not run as this page.
    if media_type.starts_with("image/") {
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; default-src 'none'; style-src 'unsafe-inline'"),
        );
    }
    response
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
    body: Body,
) -> Result<StatusCode, Problem> {
    let folder = backend.received(&folder).ok_or(Problem::Gone)?;
    let path = inside(folder.path(), &path).ok_or(Problem::BadName)?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut file = tokio::fs::File::create_new(&path).await?;
    let mut parts = body.into_data_stream();
    while let Some(part) = parts.next().await {
        let part = part.map_err(|error| Problem::Other(error.to_string()))?;
        file.write_all(&part).await?;
    }
    file.flush().await?;
    drop::<Arc<_>>(folder);
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::encoded;

    #[test]
    fn names_are_safe_in_an_address() {
        assert_eq!(encoded("a-B._9"), "a-B._9");
        assert_eq!(encoded("\r\n\"&/=å"), "%0D%0A%22%26%2F%3D%C3%A5");
    }
}
