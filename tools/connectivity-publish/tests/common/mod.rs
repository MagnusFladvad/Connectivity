//! What the tests share.

use std::fs;
use std::process::Command;

/// Runs a program that must succeed; returns its output.
pub fn run(command: &mut Command) -> String {
    let out = command.output().expect("the program starts");
    assert!(
        out.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("text")
}

/// Serves `folder` on this computer; returns its address.
pub async fn serve(folder: std::path::PathBuf) -> String {
    let files = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let file = folder.join(uri.path().trim_start_matches('/'));
        async move { fs::read(file).map_err(|_| axum::http::StatusCode::NOT_FOUND) }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move { axum::serve(listener, files).await });
    format!("http://{address}")
}
