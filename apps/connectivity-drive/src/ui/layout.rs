//! Looks at every page with long names and several accounts, at the sizes that
//! windows have. The items are made up ([`Samples`]): this checks the layout,
//! and nothing about a service.

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use accounts_client::{AccountInfo, Accounts, App, Service};
use app_testkit::{Page, Scheme};
use app_ui::Platform;
use app_ui::web::{Options, Web};
use connectivity::TestService;
use tokio::task::JoinHandle;

use crate::folders::{Folders, serve};
use crate::opened::Opener;
use crate::testing::{LONG, Samples};
use crate::{Backend, Hub, Problem, Ready};

struct Setup {
    link: String,
    ready: Ready,
    _service: TestService,
    folder: tempfile::TempDir,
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
    // A program for every file, until there is a file "close".
    let program = at.join("program");
    let script =
        "#!/bin/sh\necho ready; while [ -d \"$2\" -a ! -e \"$2/close\" ]; do sleep .05; done";
    std::fs::write(&program, script).expect("writes");
    let may_run = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(&program, may_run).expect("may run");
    let backend = Backend::with(hub, folders, Opener::at(at, Some(program)));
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
        folder,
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

/// Opens the menu of a file, and uses an action in it.
async fn choose(page: &Page, name: &str, action: &str) {
    page.click("button", &format!("More for {name}")).await;
    page.click("button", action).await;
}

async fn loaded(page: &Page) {
    let loaded = "!document.querySelector('main').innerText.includes('Loading…')";
    page.until("it is loaded", loaded).await;
}

async fn walk(platform: Platform, scheme: Scheme) {
    let setup = start(platform).await;
    let page = Page::open(&setup.link, scheme).await;
    let name = |name: &str| format!("{platform:?}-{name}").to_lowercase();
    let service = Service::ALL[0].name();

    // Every account is a folder on the first page, and none comes before.
    page.see("heading", "All files").await;
    page.read("1.5 GB of 5.0 GB").await;
    look(&page, &name("all")).await;
    page.click("button", &format!("{TWO}, {service}")).await;
    page.see("heading", TWO).await;
    page.see("button", "Computers").await;
    look(&page, &name("folder")).await;

    page.click("button", "Grid").await;
    page.until("it is a grid", &shown_as("Grid")).await;
    look(&page, &name("grid")).await;
    page.click("button", "List").await;
    page.until("it is a list", &shown_as("List")).await;
    page.click("button", "Changed").await;
    page.click("button", "Size").await;
    page.click("button", "Name").await;

    page.click("button", "More for budget.ods").await;
    page.see("button", "Version history").await;
    look(&page, &name("menu")).await;
    page.press("Escape").await;
    page.gone("button", "Version history").await;
    page.focused("More for budget.ods").await;
    for (action, title) in [
        ("Share", "Share budget.ods"),
        ("Rename", "Rename"),
        ("Move", "Move budget.ods"),
        ("Copy", "Copy budget.ods"),
        ("Version history", "Version history of budget.ods"),
        ("Details", "budget.ods"),
    ] {
        choose(&page, "budget.ods", action).await;
        page.see("dialog", title).await;
        page.until(
            "it is there",
            "!document.querySelector('.dialog').innerText.includes('…')",
        )
        .await;
        look(&page, &name(&action.replace(' ', "").to_lowercase())).await;
        page.press("Escape").await;
        page.gone("dialog", title).await;
    }

    page.click("checkbox", "Select budget.ods").await;
    page.click("checkbox", "Select Documents").await;
    page.read("2 selected").await;
    look(&page, &name("several")).await;
    page.click("button", "Clear").await;
    page.click("button", "Computers").await;
    page.see("heading", "Computers").await;
    page.read("Synced").await;
    look(&page, &name("computers")).await;
    page.click("button", "All files").await;

    for entry in ["Recent", "Shared", "Trash", "Transfers", "Settings"] {
        page.click("button", entry).await;
        page.see("heading", entry).await;
        loaded(&page).await;
        look(&page, &name(entry)).await;
    }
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
async fn a_name_that_cant_be_used_is_told() {
    let setup = start(Platform::Web).await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", &format!("{ONE}, {}", Service::ALL[0].name()))
        .await;
    // A question that takes the focus from its field loses what is typed.
    page.until(
        "it is watched",
        "document.addEventListener('focusin', (event) => {
            window.taken ||= event.target.role === 'dialog';
        }) || true",
    )
    .await;
    page.click("button", "New folder").await;
    page.write("textbox", "Name of the folder", "a/b").await;
    page.press("Enter").await;
    page.read("The name can't be empty or contain a slash.")
        .await;
    page.gone("dialog", "New folder").await;
    page.until("the field kept the focus", "!window.taken")
        .await;
    look(&page, "bad-name").await;
    page.click("button", "Close this message").await;
    page.gone("button", "Close this message").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_tells_whether_it_is_on_this_computer() {
    let setup = start(Platform::Desktop).await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", &format!("{ONE}, {}", Service::ALL[0].name()))
        .await;
    page.click("button", "budget.ods").await;
    page.read("On this computer").await;
    page.click("button", LONG).await;
    page.read("Downloading 32%").await;
    look(&page, "local").await;
    page.click("button", "Grid").await;
    page.until("it is a grid", &shown_as("Grid")).await;
    look(&page, "local-grid").await;
    page.click("button", "List").await;
    page.click("button", "Transfers 1").await;
    page.read("It opens when it is ready.").await;
    look(&page, "local-transfers").await;
    page.click("button", &format!("Stop downloading {LONG}"))
        .await;
    page.read("Downloads and copies appear here while they run.")
        .await;

    // How it goes for the first file that is closed is said once.
    let close = setup.folder.path().join("close");
    std::fs::write(&close, "").expect("closes");
    let closed = "budget.ods is closed, and its copy is deleted from this computer.";
    page.read(closed).await;
    look(&page, "local-closed").await;
    page.click("button", "Recent").await;
    page.click("button", "budget.ods").await;
    page.until(
        "it is closed too",
        "document.querySelector('.item') && !document.querySelector('.local')",
    )
    .await;
    assert!(!page.text().await.contains(closed));
}

/// Shows the folder of the second account, as the program in the background
/// does.
async fn serve_one(setup: &Setup) -> (Vec<AccountInfo>, JoinHandle<Result<(), Problem>>) {
    let Ready { hub, folders, .. } = setup.ready.clone();
    let accounts = hub.accounts().await.expect("lists");
    let chosen = serde_json::to_vec(&[&accounts[1].id]).expect("JSON");
    std::fs::create_dir_all(hub.folder()).expect("makes");
    std::fs::write(hub.folder().join("folders.json"), chosen).expect("writes");
    let serving = tokio::spawn(async move { serve(hub, &folders).await });
    (accounts, serving)
}

/// Named in the environment of a second run of this program, whose desktop
/// only notes what it was asked to open.
const NOTE: &str = "CONNECTIVITY_TEST_NOTE";

#[tokio::test(flavor = "multi_thread")]
async fn the_file_explorer_opens_where_the_user_is() {
    let Some(note) = std::env::var_os(NOTE) else {
        let folder = tempfile::tempdir().expect("a folder");
        let opener = folder.path().join("xdg-open");
        let script = format!("#!/bin/sh\necho \"$1\" >> \"${NOTE}\"");
        std::fs::write(&opener, script).expect("writes");
        let may_run = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&opener, may_run).expect("may run");
        let path = std::env::var("PATH").expect("a path");
        let run = tokio::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "--nocapture"])
            .arg("ui::layout::the_file_explorer_opens_where_the_user_is")
            .env(NOTE, folder.path().join("note"))
            .env("PATH", format!("{}:{path}", folder.path().display()))
            // Without one, nothing can be asked to select files.
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere")
            .status()
            .await;
        assert!(run.expect("runs").success());
        return;
    };
    let asked = async |place: &std::path::Path| {
        let started = std::time::Instant::now();
        loop {
            let asked = std::fs::read_to_string(&note).unwrap_or_default();
            if asked.ends_with('\n') {
                assert_eq!(std::path::Path::new(asked.trim_end()), place);
                return std::fs::remove_file(&note).expect("forgets");
            }
            assert!(
                started.elapsed().as_secs() < 10,
                "{} is not opened",
                place.display()
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    let setup = start(Platform::Desktop).await;
    let (accounts, serving) = serve_one(&setup).await;
    let folders = setup.ready.folders.clone();
    let service = Service::ALL[0].name();
    let page = Page::open(&setup.link, Scheme::Dark).await;

    // No account comes before the other, so it asks. The folder that was off
    // is turned on, and can be turned off again at once.
    page.see("heading", "All files").await;
    page.click("button", "Show in file explorer").await;
    page.see("dialog", "Show which account?").await;
    look(&page, "explorer-which").await;
    page.click("button", &format!("{ONE} ({service})")).await;
    asked(&folders.place(&accounts[0])).await;
    page.read(&format!("{ONE} ({service}) is in the file explorer now."))
        .await;
    assert!(folders.is_shown(&accounts[0]));
    look(&page, "explorer-on").await;
    page.click("button", "Turn off").await;
    page.read("The folder is gone from the file explorer.")
        .await;
    assert!(!folders.is_shown(&accounts[0]));

    let place = folders.place(&accounts[1]);
    page.click("button", &format!("{TWO}, {service}")).await;
    page.see("heading", TWO).await;
    page.click("button", "Documents").await;
    page.see("heading", "Documents").await;
    page.click("button", "Show in file explorer").await;
    asked(&place.join("Documents")).await;
    // The menu's first entry has the focus.
    page.click("button", "More for notes.txt").await;
    page.until(
        "it is in the menu",
        "document.activeElement.closest('#item-menu')",
    )
    .await;
    page.press("Enter").await;
    asked(&place).await;
    folders.choose(&accounts[1], false).await.expect("hides");
    serving.await.expect("ends").expect("ends well");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_switch_shows_an_account_in_the_file_explorer() {
    let setup = start(Platform::Desktop).await;
    let folders = setup.ready.folders.clone();
    let (accounts, serving) = serve_one(&setup).await;
    let (one, two) = (&accounts[0], &accounts[1]);

    let page = Page::open(&setup.link, Scheme::Light).await;
    page.see("heading", "All files").await;
    page.click("button", "Settings").await;
    page.see("region", ONE).await;
    let is = |at: usize, on: bool| {
        format!(
            "document.querySelectorAll('[role=switch]')[{at}]?.getAttribute('aria-checked') === '{on}'"
        )
    };
    page.until("the first is off", &is(0, false)).await;
    page.until("the second is on", &is(1, true)).await;
    page.click("switch", "Show in file explorer").await;
    page.read("The folder is in the file explorer now.").await;
    page.until("the first is on", &is(0, true)).await;
    assert!(folders.is_shown(one) && folders.is_shown(two));
    page.click("switch", "Show in file explorer").await;
    page.read("The folder is gone from the file explorer.")
        .await;
    assert!(!folders.is_shown(one) && folders.is_shown(two));
    folders.choose(two, false).await.expect("hides");
    serving.await.expect("ends").expect("ends well");

    // A browser may be on another computer.
    let setup = start(Platform::Web).await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.see("heading", "All files").await;
    page.click("button", "Settings").await;
    page.see("region", ONE).await;
    page.gone("switch", "Show in file explorer").await;
}
