//! Looks at every page with long names and several accounts, at the sizes that
//! windows have. The items are made up ([`Samples`]): this checks the layout,
//! and nothing about a service.

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use accounts_client::{Accounts, App, Service};
use app_testkit::{Page, Scheme};
use connectivity::TestService;

use crate::opened::Opener;
use crate::testing::{LONG, Samples, item};
use crate::{Backend, Content, Drive, Hub, IfTaken, Job, Kind};

#[path = "../../tests/common/drops.rs"]
mod drops;
use drops::take_drops;

struct Setup {
    link: String,
    drive: Arc<Drive>,
    _service: TestService,
    folder: tempfile::TempDir,
}

const ONE: &str = "LONGTESTACCOUNT@proton.example";
const TWO: &str = "somebody.else.entirely@proton.example";

async fn start() -> Setup {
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
    let at = folder.path();
    // A program for every file, until there is a file "close".
    let program = at.join("program");
    let script =
        "#!/bin/sh\necho ready; while [ -d \"$2\" -a ! -e \"$2/close\" ]; do sleep .05; done";
    std::fs::write(&program, script).expect("writes");
    let may_run = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(&program, may_run).expect("may run");
    let backend = Backend::with(Drive::with(Arc::new(hub), Opener::at(at, Some(program))));
    let drive = backend.hub().await.expect("is ready");
    let link = app_testkit::show(super::program(backend), at).await;
    Setup {
        link,
        drive,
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

async fn walk(scheme: Scheme) {
    let setup = start().await;
    let page = Page::open(&setup.link, scheme).await;
    let name = |name: &str| format!("{scheme:?}-{name}").to_lowercase();
    let service = Service::ALL[0].name();

    // Every account is a folder on the first page, and none comes before.
    page.see("heading", "All files").await;
    page.read("1.5 GB of 5.0 GB").await;
    look(&page, &name("all")).await;
    page.click("button", &format!("{TWO} {service}")).await;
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
async fn every_page_fits_its_window_in_the_light() {
    walk(Scheme::Light).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_fits_its_window_in_the_dark() {
    walk(Scheme::Dark).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_cant_be_used_is_told() {
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", &format!("{ONE} {}", Service::ALL[0].name()))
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
    page.click("button", "Close").await;
    page.gone("button", "Close").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_notice_covers_no_button_of_a_question() {
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", &format!("{ONE} {}", Service::ALL[0].name()))
        .await;
    choose(&page, "budget.ods", "Share").await;
    page.click("button", "Save link settings").await;
    page.read("The link is changed.").await;
    page.until(
        "the buttons can be seen",
        "(() => { const notice = document.querySelector('.message:not(:empty)').getBoundingClientRect();
            const buttons = [...document.querySelectorAll('.dialog > .buttons button')];
            buttons[0].scrollIntoView();
            return buttons.length === 2 && buttons.every((button) => {
                const place = button.getBoundingClientRect();
                return place.top >= notice.bottom || place.bottom <= notice.top;
            }); })()",
    )
    .await;
    look(&page, "notice").await;
    page.click("button", "Stop sharing").await;
    page.see("dialog", "Stop sharing budget.ods?").await;
}

/// Waits until this is the first item.
async fn first(page: &Page, name: &str) {
    let first =
        format!("document.querySelector('.file .name > :first-child')?.innerText === '{name}'");
    page.until(&format!("{name} is first"), &first).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_newest_in_the_trash_come_first_until_the_user_sorts() {
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", "Trash").await;
    first(&page, "notes.txt").await;
    page.click("button", "Name").await;
    first(&page, "Documents").await;
    page.click("button", "Deleted").await;
    first(&page, "Pictures from the summer holiday").await;
    // What is chosen here is for this page.
    page.click("button", "Name").await;
    page.click("button", "All files").await;
    page.click("button", "Trash").await;
    first(&page, "notes.txt").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_trash_gives_back_and_deletes_only_what_is_chosen() {
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    // The trash shows both accounts, so each name is there twice.
    let accounts = setup.drive.hub.accounts().await.expect("lists");
    let second = setup.drive.hub.files(&accounts[1].id).await;
    let second = second.expect("is there");
    let all = second.trashed().await.expect("lists");
    let ids: Vec<_> = all.iter().map(|item| item.id.clone()).collect();
    second.restore(&ids).await.expect("empties");

    page.click("button", "Trash").await;
    page.see("heading", "Trash").await;
    page.click("button", "More for q").await;
    page.see("button", "Restore").await;
    look(&page, "trash-menu").await;
    page.click("button", "Restore").await;
    page.read("q is back where it was.").await;
    page.gone("button", "q").await;
    for name in ["i", "budget.ods"] {
        page.click("checkbox", &format!("Select {name}")).await;
    }
    page.read("2 selected").await;
    page.click("button", "Delete forever").await;
    page.see("dialog", "Delete 2 items forever?").await;
    page.read("budget.ods").await;
    look(&page, "delete-forever").await;
    page.press("Escape").await;
    page.see("button", "i").await;
    page.click("button", "Delete forever").await;
    page.see("dialog", "Delete 2 items forever?").await;
    // The one on the page behind can't be used now.
    page.click("button", "Delete forever").await;
    page.gone("button", "i").await;
    page.gone("button", "budget.ods").await;
    page.see("button", "notes.txt").await;
    let accounts = setup.drive.hub.accounts().await.expect("lists");
    let first = setup.drive.hub.files(&accounts[0].id).await;
    let left = first.expect("is there").trashed().await.expect("lists");
    assert_eq!(left.len(), all.len() - 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_reading_of_every_name_tells_how_far_it_is() {
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.read("1.5 GB of 5.0 GB").await;
    page.click("button", "Recent").await;
    page.read("412 names so far").await;
    look(&page, "names-read").await;
    page.see("heading", "Recent").await;
    page.gone("status", "Loading…").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_without_a_drive_says_how_to_get_one() {
    let setup = start().await;
    let accounts = setup.drive.hub.accounts().await.expect("lists");
    let unopened = Samples {
        is_unopened: true,
        ..Samples::default()
    };
    setup.drive.hub.put(&accounts[0].id, Arc::new(unopened));
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.read("Not set up yet").await;
    page.read("1.5 GB of 5.0 GB").await;
    look(&page, "unopened-all").await;
    let advice = "This account has no drive yet. Open it once in the browser to set it up.";
    page.click("button", "Settings").await;
    page.read(advice).await;
    look(&page, "unopened-settings").await;
    page.click("button", "All files").await;
    let service = Service::ALL[0].name();
    page.click("button", &format!("{ONE} {service}")).await;
    page.see("heading", "Can't show this").await;
    page.read(advice).await;
    page.see("link", "Open in browser").await;
    look(&page, "unopened-folder").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_tells_whether_it_is_on_this_computer() {
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", &format!("{ONE} {}", Service::ALL[0].name()))
        .await;
    page.click("button", "budget.ods").await;
    page.read("Open, on this computer").await;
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
    page.read("What is on its way appears here.").await;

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
        "document.querySelector('.file') && !document.querySelector('main').innerText.includes('on this computer')",
    )
    .await;
    assert!(!page.text().await.contains(closed));
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_dragged_into_a_folder() {
    let setup = start().await;
    let from = setup.folder.path().join("from");
    std::fs::create_dir_all(from.join("Trip/Inner")).expect("makes");
    for name in ["a b.txt", "Trip/b.txt", "Trip/Inner/c.txt", "d.txt"] {
        std::fs::write(from.join(name), name).expect("writes");
    }
    // A window learns where files are, and a browser tells only their names. So
    // they are found from here. Nothing else in these tests asks where it is.
    std::env::set_current_dir(&from).expect("goes there");
    let (file, trip, other) = (from.join("a b.txt"), from.join("Trip"), from.join("d.txt"));
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", &format!("{TWO} {}", Service::ALL[0].name()))
        .await;
    page.click("button", "Documents").await;
    page.see("heading", "Documents").await;
    page.see("button", "notes.txt").await;

    take_drops(&page).await;
    let is_shown = "getComputedStyle(document.querySelector('.drop-here')).display === 'grid'";
    // Files are dragged to a fixed spot. The end of the list is all files, so no
    // folder can be there, however tall the rows are with this computer's fonts.
    let to_the_end = "[...document.querySelectorAll('[data-key]')].at(-1).scrollIntoView(false)";
    page.until("the files are shown", &format!("({to_the_end}, true)"))
        .await;
    page.drag(&[&file]).await;
    page.until("it says where they go", is_shown).await;
    page.read("Drop to move to Documents").await;
    look(&page, "drop").await;
    page.drop_in(&[&file, &trip]).await;
    page.until("it is over", &format!("!({is_shown})")).await;
    page.read("2 items are moved to Documents.").await;
    assert!(!file.exists() && !trip.exists(), "they are moved");
    page.see("button", "a b.txt").await;
    page.click("button", "Trip").await;
    page.see("button", "b.txt").await;
    page.click("button", "Inner").await;
    page.see("button", "c.txt").await;

    // A question that is open takes none.
    page.click("button", "New folder").await;
    page.see("dialog", "New folder").await;
    page.drop_in(&[&other]).await;
    page.click("button", "Cancel").await;
    page.gone("dialog", "New folder").await;
    assert!(other.exists(), "it stays");

    // Where no folder is shown, it asks for one.
    page.click("button", "All files").await;
    page.drop_in(&[&other]).await;
    page.see("dialog", "Move d.txt").await;
    look(&page, "drop-where").await;
    page.click("button", "Move here").await;
    page.read("d.txt is moved to ").await;
    // More can be added to what is chosen for an upload, which only copies.
    std::fs::write(&file, "again").expect("writes");
    page.click("button", "Upload").await;
    page.see("dialog", "Upload").await;
    page.drop_in(&[&file]).await;
    page.read("a b.txt").await;
    look(&page, "upload").await;
    page.click("button", "Start upload").await;
    page.gone("dialog", "Upload").await;
    page.click("button", &format!("{ONE} {}", Service::ALL[0].name()))
        .await;
    page.see("button", "d.txt").await;
    page.see("button", "a b.txt").await;
    assert!(file.exists() && !other.exists());

    // Each went up once, and the one over the question nowhere.
    let accounts = setup.drive.hub.accounts().await.expect("lists");
    let mut count = 0;
    for account in accounts {
        let files = setup.drive.hub.files(&account.id).await.expect("is there");
        let all = files.list(&files.top()).await.expect("lists");
        count += all.iter().filter(|one| one.name == "d.txt").count();
    }
    assert_eq!(count, 1);
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).expect("goes back");
}

/// The window of one account, with "Box" and three files that were added.
async fn with_files(setup: &Setup) -> (Page, Arc<dyn crate::DriveService>) {
    let accounts = setup.drive.hub.accounts().await.expect("lists");
    let second = accounts.iter().find(|one| one.email == TWO);
    let second = second.expect("is there").id.clone();
    let files = setup.drive.hub.files(&second).await.expect("is there");
    let top = files.top();
    let work = files.create_folder(&top, "Work").await.expect("makes").id;
    files.create_folder(&work, "Box").await.expect("makes");
    for name in ["one.txt", "two.txt", "three.txt"] {
        let content = Content {
            reader: Box::new(name.as_bytes()),
            size: name.len() as u64,
            modified: std::time::UNIX_EPOCH,
            way: None,
        };
        files.upload(&work, name, content).await.expect("adds");
    }
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", &format!("{TWO} {}", Service::ALL[0].name()))
        .await;
    page.click("button", "Work").await;
    page.see("button", "one.txt").await;
    (page, files)
}

#[tokio::test(flavor = "multi_thread")]
async fn items_are_dragged_onto_folders_and_accounts() {
    let setup = start().await;
    let (page, _) = with_files(&setup).await;
    let (one, folder) = (("button", "one.txt"), ("button", "Box"));

    // One alone, and then back again.
    let held = page.carry(one, folder, false).await;
    page.read("Drop to move one.txt to Box").await;
    page.read("Hold Ctrl to copy instead").await;
    look(&page, "drag-one").await;
    let held = {
        page.let_go(held).await;
        page.read("one.txt is moved to Box.").await;
        page.gone("button", "one.txt").await;
        look(&page, "moved").await;
        page.click("button", "Undo").await;
        page.read("one.txt is back.").await;
        page.see("button", "one.txt").await;

        // With Ctrl it stays. Everything that is selected goes along.
        page.click_with("Control", "button", "three.txt").await;
        page.click_with("Shift", "button", "one.txt").await;
        page.read("2 selected").await;
        page.carry(one, folder, true).await
    };
    page.read("Drop to copy 2 items to Box").await;
    page.read("Let go of Ctrl to move instead").await;
    page.let_go(held).await;
    page.read("2 items are copied to Box.").await;
    page.see("button", "one.txt").await;

    // To another account, over its name at the side.
    let name = format!("{ONE} {}", Service::ALL[0].name());
    let held = page.carry(one, ("button", &name), false).await;
    page.read(&format!("Drop to move one.txt to {ONE}")).await;
    look(&page, "drag-account").await;
    page.let_go(held).await;
    page.read("one.txt is moved to ").await;
    page.gone("button", "one.txt").await;
    page.click("button", "Box").await;
    page.see("button", "one.txt").await;
    page.see("button", "three.txt").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_shortcut_works() {
    let setup = start().await;
    let (page, files) = with_files(&setup).await;
    page.press("Control+v").await;
    page.read("Nothing is cut or copied yet.").await;
    page.press("Control+x").await;
    page.read("Select something first.").await;
    page.press("Control+a").await;
    page.read("4 selected").await;
    page.click_with("Control", "button", "Box").await;
    page.read("3 selected").await;

    // Cut, thought better of, and cut again.
    let cut = "document.querySelectorAll('[data-cut]').length";
    page.press("Control+x").await;
    page.read("3 items are cut.").await;
    page.until("they are dimmed", &format!("{cut} === 3")).await;
    look(&page, "cut").await;
    page.press("Escape").await;
    page.until("they are not", &format!("{cut} === 0")).await;
    page.press("Control+x").await;
    page.until("they are dimmed", &format!("{cut} === 3")).await;
    page.click("button", "Box").await;
    page.read("This folder is empty.").await;
    page.press("Control+v").await;
    page.read("3 items are moved to Box.").await;
    page.see("button", "two.txt").await;
    page.press("Control+z").await;
    page.read("3 items are back.").await;
    page.gone("button", "two.txt").await;

    // A copy beside the original counts on, and never twice.
    page.click("button", "Work").await;
    page.see("button", "two.txt").await;
    page.focus("button", "two.txt").await;
    page.press("Control+c").await;
    page.read("two.txt is copied.").await;
    page.press("Control+v").await;
    page.see("button", "two (2).txt").await;
    page.focus("button", "two (2).txt").await;
    page.press("Control+c").await;
    page.read("two (2).txt is copied.").await;
    page.press("Control+v").await;
    page.see("button", "two (3).txt").await;

    page.focus("button", "two (3).txt").await;
    page.press("F2").await;
    page.write("textbox", "New name", "last.txt").await;
    // In a field, the keys are the field's own.
    page.press("Control+a").await;
    page.press("Delete").await;
    page.write("textbox", "New name", "last.txt").await;
    page.press("Enter").await;
    page.see("button", "last.txt").await;
    page.focus("button", "last.txt").await;
    page.press("Delete").await;
    page.read("last.txt is in the trash.").await;
    page.gone("button", "last.txt").await;

    // On a page that is no folder, it asks where.
    page.focus("button", "two.txt").await;
    page.press("Control+x").await;
    page.click("button", "All files").await;
    page.press("Control+v").await;
    page.see("dialog", "Move two.txt").await;
    page.click("button", "Move here").await;
    page.read(&format!("two.txt is moved to {TWO}")).await;
    let work = files.list(&files.top()).await.expect("lists");
    let work = work
        .iter()
        .find(|one| one.name == "Work")
        .expect("is there");
    let left = files.list(&work.id).await.expect("lists");
    assert!(left.iter().all(|one| one.name != "two.txt"), "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_answer_is_enough_for_all_names_that_are_taken() {
    let setup = start().await;
    let (page, _) = with_files(&setup).await;
    page.press("Control+a").await;
    page.click_with("Control", "button", "Box").await;
    page.press("Control+c").await;
    page.click("button", "Box").await;
    page.press("Control+v").await;
    page.read("3 items are copied to Box.").await;
    page.press("Control+v").await;
    page.see("dialog", "The name is taken").await;
    page.see("button", "New version").await;
    page.click(
        "checkbox",
        "Do the same for the other 2 that are already there",
    )
    .await;
    look(&page, "taken-all").await;
    page.click("button", "Keep both").await;
    page.read("3 items are copied to Box.").await;
    for name in ["one (2).txt", "two (2).txt", "three (2).txt"] {
        page.see("button", name).await;
    }

    // One after the other.
    page.press("Control+v").await;
    for name in ["one.txt", "three.txt", "two.txt"] {
        page.read(&format!("something called {name}")).await;
        page.click("button", "Skip").await;
    }
    page.gone("dialog", "The name is taken").await;
    page.read("3 items are left out.").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_on_this_computer_is_replaced_only_if_the_user_says_so() {
    let setup = start().await;
    let to = setup.folder.path().join("to");
    std::fs::create_dir(&to).expect("makes");
    let name = "notes.txt";
    let there = to.join(name);
    std::fs::write(&there, "mine").expect("writes");
    let accounts = setup.drive.hub.accounts().await.expect("lists");
    let _ = setup.drive.transfers.start(Job::Download {
        account: accounts[0].id.clone(),
        item: item(name, Kind::File),
        version: None,
        to,
        if_taken: IfTaken::Ask,
        merge: true,
        then_trash: true,
    });
    let page = Page::open(&setup.link, Scheme::Dark).await;
    page.click("button", "Transfers 1").await;
    page.see("button", &format!("Keep both {name}")).await;
    look(&page, "taken-here").await;
    assert_eq!(std::fs::read_to_string(&there).expect("reads"), "mine");
    page.click("button", &format!("Replace {name}")).await;
    page.read("Done").await;
    let now = std::fs::read_to_string(&there).expect("reads");
    assert!(now.starts_with("A line of text"), "{now}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_batch_is_stopped() {
    let setup = start().await;
    let (page, _) = with_files(&setup).await;
    // One that never ends, and one more.
    page.click("button", TWO).await;
    page.click_with("Control", "button", LONG).await;
    page.click_with("Control", "button", "q").await;
    page.press("Control+x").await;
    let name = format!("{ONE} {}", Service::ALL[0].name());
    page.click("button", &name).await;
    page.click("button", "New folder").await;
    page.write("textbox", "Name of the folder", "Empty").await;
    page.press("Enter").await;
    page.click("button", "Empty").await;
    page.read("This folder is empty.").await;
    page.press("Control+v").await;
    page.read("Moving 2 items to Empty.").await;
    look(&page, "moving").await;
    page.click("button", "Stop all").await;
    page.read("Stopped. What had already arrived is kept.")
        .await;
}

/// What the user chose for a spot, as it is kept.
fn rule_kept(setup: &Setup, spot: &crate::Spot) -> Option<crate::Rule> {
    setup.drive.choices.now().rules.own(spot)
}

#[tokio::test(flavor = "multi_thread")]
async fn download_rules_are_set_and_removed() {
    use crate::{Rule, Spot};
    let setup = start().await;
    let accounts = setup.drive.hub.accounts().await.expect("lists");
    let first = accounts[0].id.clone();
    let documents = Spot::Item(first.clone(), crate::ItemId::new("my", "Documents"));
    let page = Page::open(&setup.link, Scheme::Light).await;
    let keep = "Always keep Downloaded right away, and stays on this computer.";
    let used = "Keep after use Downloaded when it is opened, and stays on this computer.";

    page.click(
        "button",
        "Download rule of everything: Free up after use, its own",
    )
    .await;
    page.see("dialog", "Download rule for everything").await;
    page.click("radio", used).await;
    page.click("button", "Save").await;
    page.read("Everything without a nearer rule: keep after use.")
        .await;
    assert_eq!(
        rule_kept(&setup, &Spot::Everything),
        Some(Rule::KeepAfterUse)
    );

    page.click("button", &format!("{ONE} {}", Service::ALL[0].name()))
        .await;
    page.read("Download rule here").await;
    choose(&page, "Documents", "Download rule").await;
    page.see("dialog", "Download rule for Documents").await;
    page.read("Which rule counts").await;
    page.click("radio", keep).await;
    look(&page, "rule").await;
    page.click("button", "Save").await;
    page.read("Documents: always keep.").await;
    assert_eq!(rule_kept(&setup, &documents), Some(Rule::AlwaysKeep));
    page.see("button", "Download rule of Documents: Always keep, its own")
        .await;
    look(&page, "rules-in-list").await;
    // What is in it gets the rule from it.
    page.click("button", "Documents").await;
    let from = format!("from /{ONE}/Documents");
    page.see(
        "button",
        &format!("Download rule of budget.ods: Always keep, {from}"),
    )
    .await;

    page.click("checkbox", "Select budget.ods").await;
    page.click("checkbox", "Select notes.txt").await;
    page.click("button", "Rule").await;
    page.see("dialog", "Download rule for 2 items").await;
    page.click("button", "Cancel").await;
    page.click("button", "Clear").await;

    page.click("button", "Settings").await;
    page.click("button", "Add a rule").await;
    page.see("dialog", "Add a download rule").await;
    look(&page, "add-rule").await;
    page.click("button", "Save").await;
    page.read(&format!("{ONE}: always keep.")).await;
    assert_eq!(
        rule_kept(&setup, &Spot::Account(first)),
        Some(Rule::AlwaysKeep)
    );
    look(&page, "rules-in-settings").await;
    let path = format!("/{ONE}/Documents");
    page.set(
        "combobox",
        &format!("Download rule of {path}"),
        "Keep after use",
    )
    .await;
    page.click("button", &format!("Remove the rule of {path}"))
        .await;
    page.read("is removed.").await;
    assert_eq!(rule_kept(&setup, &documents), None);
    page.click("button", "Undo").await;
    page.see("button", &format!("Remove the rule of {path}"))
        .await;
    assert_eq!(rule_kept(&setup, &documents), Some(Rule::KeepAfterUse));
}

#[tokio::test(flavor = "multi_thread")]
async fn something_is_mounted_and_taken_away() {
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Dark).await;
    let at = setup.folder.path().join("here");
    let place = at.display().to_string();
    page.click("button", "Settings").await;
    page.read("Nothing is mounted.").await;
    page.click("button", "Mount something").await;
    page.see("dialog", "Mount something").await;
    page.set("combobox", "What", "An account or a folder").await;
    page.see("group", "Folders").await;
    page.set("combobox", "What", "Everything, all accounts")
        .await;
    page.write("textbox", "With the name", "a/b").await;
    page.click("button", "Mount").await;
    page.read("Type a name without").await;
    page.set("combobox", "Put it in", "Another place").await;
    page.write("textbox", "Full path", "not/full").await;
    page.click("button", "Mount").await;
    page.read("Type a full path that starts with").await;
    page.write("textbox", "Full path", &place).await;
    look(&page, "mount").await;
    page.click("button", "Mount").await;
    page.read(&format!("all accounts is mounted at {place}."))
        .await;
    assert_eq!(setup.drive.choices.now().mounts.len(), 1);
    look(&page, "mounted").await;
    page.click("button", "Change where / is mounted").await;
    page.see("dialog", "Mounted: all accounts").await;
    page.click("button", "Cancel").await;
    page.click("button", "All files").await;
    page.click("button", "Change mount").await;
    page.see("dialog", "Mounted: all accounts").await;
    page.click("button", "Unmount").await;
    page.read("Nothing is deleted in Drive.").await;
    assert!(setup.drive.choices.now().mounts.is_empty());
    page.click("button", "Undo").await;
    page.click("button", "Settings").await;
    page.click("button", "Unmount /").await;
    page.read("Nothing is mounted.").await;

    // A folder of an account, from its menu.
    page.click("button", &format!("{ONE} {}", Service::ALL[0].name()))
        .await;
    page.click("button", "Mount").await;
    page.see("dialog", &format!("Mount {ONE}")).await;
    page.click("button", "Cancel").await;
    page.click("button", "All files").await;
    page.click(
        "button",
        &format!("More for {ONE} ({})", Service::ALL[0].name()),
    )
    .await;
    // The top of the page has a button with the same name.
    page.see("button", "Download rule").await;
    page.until(
        "the menu's entry is used",
        "[...document.querySelectorAll('#item-menu button')]\
         .find((one) => one.innerText === 'Mount').click() || true",
    )
    .await;
    page.see("dialog", &format!("Mount {ONE}")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn columns_are_hidden_and_moved() {
    use crate::Column;
    let setup = start().await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.click("button", "Settings").await;
    page.click("switch", "Download rule").await;
    page.click("button", "Move up Size").await;
    page.until(
        "Size is before Changed",
        "[...document.querySelectorAll('[role=switch]')].map((one) => one.ariaLabel)\
         .join().includes('Size,Changed')",
    )
    .await;
    let columns = setup.drive.choices.now().columns;
    assert!(!columns.shows(Column::Rule));
    assert_eq!(columns.all()[2].0, Column::Size);
    page.click("button", "Move down Account").await;
    look(&page, "columns").await;
    page.click("button", "All files").await;
    page.until("no rule is shown", "!document.querySelector('.rule')")
        .await;
}
