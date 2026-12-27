//! Looks at every page with long names and several accounts, at the sizes that
//! windows have. The items are made up ([`Samples`]): this checks the layout,
//! and nothing about a service.

use std::sync::Arc;

use accounts_client::{Accounts, App, Service};
use app_testkit::{Page, Scheme};
use app_ui::Platform;
use app_ui::web::{Options, Web};
use connectivity::TestService;

use crate::folders::{Folders, serve};
use crate::testing::Samples;
use crate::{Backend, Hub, Ready};

struct Setup {
    link: String,
    ready: Ready,
    _service: TestService,
    _folder: tempfile::TempDir,
}

const ONE: &str = "LONGTESTACCOUNT@proton.example";
const TWO: &str = "somebody.else.entirely@proton.example";

async fn start(platform: Platform) -> Setup {
    let folder = tempfile::tempdir().expect("a folder");
    let mut ids = Vec::new();
    for address in [ONE, TWO] {
        ids.push(TestService::add_account(folder.path(), address).await);
    }
    let service = TestService::start(folder.path());
    let accounts = Accounts::at(service.socket(), App::Drive);
    let hub = Hub::new(accounts, folder.path().join("drive"));
    for id in &ids {
        hub.put(id, Arc::new(Samples::default()));
    }
    let options = Options {
        address: ([127, 0, 0, 1], 0).into(),
        public: None,
        key_file: folder.path().join("key"),
    };
    let at = folder.path();
    let folders = Folders::at(
        hub.folder(),
        &at.join("run/drive"),
        &at.join("config"),
        Some("/usr/bin/drive".into()),
    );
    let backend = Backend::with(hub, folders);
    let ready = backend.ready().await.expect("is ready");
    let program = super::program(backend.clone()).with(platform);
    let web = Web::bind(program, &options, crate::web::routes(backend)).await;
    let web = web.expect("listens");
    let link = web.link().to_owned();
    tokio::spawn(web.run());
    Setup {
        link,
        ready,
        _service: service,
        _folder: folder,
    }
}

/// Checks a page. If a folder for pictures is named, keeps some of it for a
/// person to look at.
async fn look(page: &Page, name: &str) {
    if let Some(folder) = std::env::var_os("CONNECTIVITY_PICTURES") {
        for (width, height) in app_testkit::SIZES {
            page.resize(width, height).await;
            // What was behind the edge is drawn a moment later.
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let file = std::path::Path::new(&folder).join(format!("{name}-{width}.png"));
            std::fs::write(file, page.picture().await).expect("the picture is stored");
        }
        page.resize(1440, 860).await;
    }
    page.check(name).await;
}

/// True once the files are shown as a list or as a grid.
fn shown_as(name: &str) -> String {
    format!(
        "[...document.querySelectorAll('[aria-label=\"Show as\"] [aria-pressed=true]')]\
         .some((button) => button.innerText === '{name}')"
    )
}

async fn walk(platform: Platform, scheme: Scheme) {
    let setup = start(platform).await;
    let page = Page::open(&setup.link, scheme).await;
    let name = |name: &str| format!("{platform:?}-{name}").to_lowercase();

    page.see("button", "budget.ods").await;
    look(&page, &name("files")).await;
    page.click("button", "New").await;
    page.see("button", "New folder").await;
    look(&page, &name("new")).await;
    page.press("Escape").await;
    page.gone("button", "New folder").await;
    page.click("button", "Grid").await;
    page.until("it is a grid", &shown_as("Grid")).await;
    look(&page, &name("grid")).await;
    page.click("button", "List").await;
    page.until("it is a list", &shown_as("List")).await;
    page.click("button", "budget.ods").await;
    page.see("button", "Next file").await;
    look(&page, &name("file")).await;
    page.click("button", "More").await;
    page.see("button", "Move to folder").await;
    look(&page, &name("more")).await;
    page.click("button", "Move to folder").await;
    page.see("dialog", "Move budget.ods").await;
    look(&page, &name("move")).await;
    page.press("Escape").await;
    page.click("button", "Share").await;
    page.see("heading", "Share budget.ods").await;
    look(&page, &name("share")).await;
    page.click("button", "Go back").await;
    page.click("button", "Documents").await;
    page.see("heading", "Documents").await;
    look(&page, &name("folder")).await;

    for entry in [
        "Recent, all accounts",
        "Shared, all accounts",
        "Deleted, all accounts",
        "Computers",
        "Shared by me",
        "Shared with me",
        "Trash",
        "Transfers",
        "Settings",
    ] {
        page.click("button", entry).await;
        page.until(
            "it is loaded",
            "!document.querySelector('main').innerText.includes('Loading…')",
        )
        .await;
        look(&page, &name(&entry.replace([' ', ','], ""))).await;
    }
    let service = Service::ALL[0].name();
    page.click("button", &format!("{TWO} {service}")).await;
    page.see("list", &format!("{TWO} ({service})")).await;
    look(&page, &name("otheraccount")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_fits_its_window() {
    walk(Platform::Web, Scheme::Light).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_of_the_window_fits_it() {
    walk(Platform::Desktop, Scheme::Dark).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_switch_shows_an_account_in_the_file_manager() {
    let setup = start(Platform::Desktop).await;
    let Ready { hub, folders, .. } = setup.ready.clone();
    let accounts = hub.accounts().await.expect("lists");
    let (one, two) = (&accounts[0], &accounts[1]);
    // With one chosen, the program runs. Here it is this test.
    let chosen = serde_json::to_vec(&[&two.id]).expect("JSON");
    std::fs::create_dir_all(hub.folder()).expect("makes");
    std::fs::write(hub.folder().join("folders.json"), chosen).expect("writes");
    let serving = tokio::spawn({
        let folders = folders.clone();
        async move { serve(hub, &folders).await }
    });

    let page = Page::open(&setup.link, Scheme::Light).await;
    page.see("button", "budget.ods").await;
    page.click("button", "Settings").await;
    page.see("region", ONE).await;
    let is = |at: usize, on: bool| {
        format!(
            "document.querySelectorAll('[role=switch]')[{at}]?.getAttribute('aria-checked') === '{on}'"
        )
    };
    page.until("the first is off", &is(0, false)).await;
    page.until("the second is on", &is(1, true)).await;
    page.click("switch", "Show in the file manager").await;
    page.read("The folder is in the file manager now.").await;
    page.until("the first is on", &is(0, true)).await;
    assert!(folders.is_shown(one) && folders.is_shown(two));
    page.click("switch", "Show in the file manager").await;
    page.read("The folder is gone from the file manager.").await;
    assert!(!folders.is_shown(one) && folders.is_shown(two));
    folders.choose(two, false).await.expect("hides");
    serving.await.expect("ends").expect("ends well");

    // A browser may be on another computer.
    let setup = start(Platform::Web).await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.see("button", "budget.ods").await;
    page.click("button", "Settings").await;
    page.see("region", ONE).await;
    page.gone("switch", "Show in the file manager").await;
}
