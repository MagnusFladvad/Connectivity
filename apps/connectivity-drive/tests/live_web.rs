//! What browsers get and send, with real files on the Proton test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use app_testkit::Site;
use common::{DOT, content, live};
use connectivity_drive::written;
use reqwest::{Client, Response, header};

/// A browser that has the key.
struct Visitor {
    client: Client,
    address: String,
    cookie: String,
}

impl Visitor {
    async fn new(site: &Site) -> Self {
        let client = Client::builder().redirect(reqwest::redirect::Policy::none());
        let client = client.build().expect("a client");
        let welcome = client.get(site.link()).send().await.expect("answers");
        let cookie = header_of(&welcome, "set-cookie");
        let (address, _) = site.link().split_once("/?key=").expect("a key");
        Self {
            client,
            address: address.to_owned(),
            cookie: cookie.split(';').next().expect("a cookie").to_owned(),
        }
    }

    async fn get(&self, query: &str) -> Response {
        let address = format!("{}/file?{query}", self.address);
        let get = self
            .client
            .get(address)
            .header(header::COOKIE, &self.cookie);
        get.send().await.expect("answers")
    }
}

fn header_of(answer: &Response, name: &str) -> String {
    let value = answer.headers().get(name).expect("is set");
    value.to_str().expect("text").to_owned()
}

/// The files in a ZIP file, and `None` for its folders.
fn unpacked(zip: &[u8]) -> BTreeMap<String, Option<String>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(zip)).expect("a ZIP file");
    let mut found = BTreeMap::new();
    for at in 0..zip.len() {
        let mut file = zip.by_index(at).expect("is there");
        let mut text = String::new();
        file.read_to_string(&mut text).expect("text");
        let text = (!file.is_dir()).then_some(text);
        found.insert(file.name().expect("a name").into_owned(), text);
    }
    found
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_browser_gets_files() {
    live(async |s| {
        let id =
            |item: &connectivity_drive::Item| format!("item={}&", written(&s.account.id, &item.id));
        let page = s.file(&s.folder.id, "Åse's page.html", "<b>old</b>").await;
        let new = s
            .files
            .upload_version(&page.id, content("<b>new</b>"))
            .await;
        new.expect("uploads");
        let site = s.site().await;
        let visitor = Visitor::new(&site).await;

        // To save: under its name, and never as something to run.
        let saved = visitor.get(&id(&page)).await;
        assert_eq!(saved.status(), 200);
        assert_eq!(
            header_of(&saved, "content-type"),
            "application/octet-stream"
        );
        let how = header_of(&saved, "content-disposition");
        assert_eq!(how, "attachment; filename*=UTF-8''%C3%85se%27s%20page.html");
        assert_eq!(saved.text().await.expect("text"), "<b>new</b>");
        // To look at: a page of someone's is text.
        let shown = visitor.get(&format!("{}show=1", id(&page))).await;
        assert_eq!(
            header_of(&shown, "content-type"),
            "text/plain; charset=utf-8"
        );
        assert!(header_of(&shown, "content-disposition").starts_with("inline"));
        assert_eq!(header_of(&shown, "x-content-type-options"), "nosniff");
        let versions = s.files.versions(&page.id).await.expect("lists");
        let old = visitor
            .get(&format!("{}version={}", id(&page), versions[1].id))
            .await;
        assert_eq!(old.text().await.expect("text"), "<b>old</b>");

        s.picture("dot.png").await;
        let listed = s.files.list(&s.folder.id).await.expect("lists");
        let dot = listed.iter().find(|item| item.name == "dot.png");
        let shown = visitor
            .get(&format!("{}show=1", id(dot.expect("is there"))))
            .await;
        assert_eq!(header_of(&shown, "content-type"), "image/png");
        // A picture may hold scripts, which must not run.
        let policy = header_of(&shown, "content-security-policy");
        assert!(policy.starts_with("sandbox; default-src 'none'"));
        assert_eq!(shown.bytes().await.expect("bytes"), DOT);

        // A folder, and several items, come packed.
        let trip = s.make("Trip").await;
        let inner = s.files.create_folder(&trip.id, "Inner").await;
        s.file(&inner.expect("makes").id, "a.txt", "a").await;
        s.file(&trip.id, "b.txt", "b").await;
        let packed = visitor.get(&id(&trip)).await;
        assert_eq!(header_of(&packed, "content-type"), "application/zip");
        assert!(header_of(&packed, "content-disposition").ends_with("Trip.zip"));
        let some = |text: &str| Some(text.to_owned());
        let expected = BTreeMap::from([
            ("Trip/".to_owned(), None),
            ("Trip/Inner/".to_owned(), None),
            ("Trip/Inner/a.txt".to_owned(), some("a")),
            ("Trip/b.txt".to_owned(), some("b")),
        ]);
        assert_eq!(unpacked(&packed.bytes().await.expect("bytes")), expected);
        let both = visitor.get(&format!("{}{}", id(&trip), id(&page))).await;
        assert!(header_of(&both, "content-disposition").ends_with("Drive.zip"));
        assert_eq!(unpacked(&both.bytes().await.expect("bytes")).len(), 5);

        // What is not there.
        assert_eq!(visitor.get("").await.status(), 404);
        assert_eq!(visitor.get("item=id:nowhere").await.status(), 404);
        let gone = visitor.get(&format!("{}version=none", id(&page))).await;
        assert!(
            gone.bytes().await.is_err(),
            "a broken file is not taken for whole"
        );
    })
    .await;
}
