//! The web server's locks.

use app_ui::web::{Options, Web};
use app_ui::{Program, package::Entry};
use axum::Router;
use axum::routing::get;
use dioxus::prelude::*;
use reqwest::{Client, StatusCode, redirect::Policy};

fn root() -> Element {
    rsx! { "hello" }
}

struct Site {
    address: String,
    key: String,
    _folder: tempfile::TempDir,
}

async fn site() -> Site {
    let folder = tempfile::tempdir().expect("a folder");
    let options = Options {
        address: ([127, 0, 0, 1], 0).into(),
        public: None,
        key_file: folder.path().join("web").join("key"),
    };
    let extra = Router::new().route("/download", get(async || "a file"));
    let web = Web::bind(
        Program::new("Test", "org.example.test", root),
        &options,
        extra,
    )
    .await
    .expect("listens");
    let (address, key) = web.link().split_once("/?key=").expect("a link with a key");
    let site = Site {
        address: address.to_owned(),
        key: key.to_owned(),
        _folder: folder,
    };
    tokio::spawn(web.run());
    site
}

fn client() -> Client {
    Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .build()
        .expect("a client")
}

#[tokio::test]
async fn nothing_is_served_without_the_key() {
    let site = site().await;
    for path in ["/", "/live", "/download", "/?key=wrong"] {
        let answer = client()
            .get(format!("{}{path}", site.address))
            .send()
            .await
            .expect("answers");
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert!(!answer.text().await.expect("text").contains("a file"));
    }
    let answer = client()
        .post(format!("{}/key", site.address))
        .form(&[("key", "wrong")])
        .send()
        .await
        .expect("answers");
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_link_lets_a_browser_in_and_drops_the_key_from_the_address() {
    let site = site().await;
    let answer = client()
        .get(format!("{}/?key={}", site.address, site.key))
        .send()
        .await
        .expect("answers");
    assert_eq!(answer.status(), StatusCode::SEE_OTHER);
    assert_eq!(answer.headers()["location"], "/");
    let cookie = answer.headers()["set-cookie"]
        .to_str()
        .expect("text")
        .to_owned();
    for part in ["HttpOnly", "SameSite=Strict"] {
        assert!(cookie.contains(part), "{cookie}");
    }
    let cookie = cookie.split(';').next().expect("a pair").to_owned();

    let page = client()
        .get(&site.address)
        .header("cookie", &cookie)
        .send()
        .await
        .expect("answers");
    assert_eq!(page.status(), StatusCode::OK);
    assert!(page.headers().contains_key("content-security-policy"));
    let file = client()
        .get(format!("{}/download", site.address))
        .header("cookie", &cookie)
        .send()
        .await
        .expect("answers");
    assert_eq!(file.text().await.expect("text"), "a file");

    let foreign = client()
        .get(format!("{}/download", site.address))
        .header("cookie", &cookie)
        .header("origin", "https://example.org")
        .send()
        .await
        .expect("answers");
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
}

#[test]
fn a_desktop_entry_has_what_menus_need() {
    let folder = tempfile::tempdir().expect("a folder");
    let entry = Entry {
        id: "org.example.test",
        name: "Test",
        comment: "A test",
        program: "test",
        categories: "Utility;",
        keywords: "test;",
        icon: "<svg/>",
    };
    entry.write(folder.path()).expect("writes");
    let share = folder.path().join("usr/share");
    assert!(share.join("licenses/test/LICENSE").exists());
    let text = std::fs::read_to_string(share.join("applications/org.example.test.desktop"))
        .expect("the entry");
    assert!(text.starts_with("[Desktop Entry]\n"));
    assert!(text.contains("\nExec=test\nIcon=org.example.test\n"));
    assert!(
        share
            .join("icons/hicolor/scalable/apps/org.example.test.svg")
            .exists()
    );
}
