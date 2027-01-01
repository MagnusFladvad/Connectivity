//! The pages with real files, in a real browser, on the Proton test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use app_testkit::{Page, Scheme, Site};
use common::{Live, content, live, new_word, soon};
use connectivity_drive::{LinkSettings, Role, described};

async fn open(s: &Live, scheme: Scheme) -> (Site, Page) {
    let site = s.site().await;
    let page = Page::open(site.link(), scheme).await;
    page.see("heading", "All files").await;
    page.check("the accounts").await;
    enter(s, &page).await;
    (site, page)
}

/// Goes from the accounts to the test's folder.
async fn enter(s: &Live, page: &Page) {
    page.click("button", "All files").await;
    let account = format!("{}, {}", s.account.name, s.account.service.name());
    page.click("button", &account).await;
    page.see("heading", &s.account.name).await;
    page.click("button", &s.folder.name).await;
    page.see("heading", &s.folder.name).await;
}

/// Goes to the transfers. The entry counts those that run.
async fn transfers(page: &Page) {
    let running = page.has("button", "Transfers 1").await;
    let entry = if running { "Transfers 1" } else { "Transfers" };
    page.click("button", entry).await;
    page.see("heading", "Transfers").await;
}

/// Opens the menu of an item, and uses an action in it.
async fn choose(page: &Page, name: &str, action: &str) {
    page.click("button", &format!("More for {name}")).await;
    page.click("button", action).await;
}

/// Keeps a picture for a person to look at, if a folder for them is named.
async fn keep(page: &Page, name: &str) {
    if let Some(folder) = std::env::var_os("CONNECTIVITY_PICTURES") {
        let file = PathBuf::from(folder).join(format!("{name}.png"));
        std::fs::write(file, page.picture().await).expect("the picture is stored");
    }
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_are_shown_renamed_and_deleted() {
    live(async |s| {
        s.files
            .create_folder(&s.folder.id, "Pictures")
            .await
            .expect("makes");
        s.file(&s.folder.id, "notes.txt", "What is in the notes")
            .await;
        let (_site, page) = open(s, Scheme::Light).await;
        page.see("link", "notes.txt").await;
        page.check("a folder").await;
        keep(&page, "folder-light").await;

        page.click("button", "More for notes.txt").await;
        page.see("button", "Rename").await;
        page.check("the menu").await;
        keep(&page, "menu-light").await;
        page.press("Escape").await;
        page.gone("button", "Rename").await;
        choose(&page, "notes.txt", "Rename").await;
        page.see("dialog", "Rename").await;
        page.check("renaming").await;
        page.write("textbox", "New name", "plan.txt").await;
        page.press("Enter").await;
        page.see("link", "plan.txt").await;

        page.click("button", "Grid").await;
        page.check("the grid").await;
        page.click("button", "List").await;
        choose(&page, "plan.txt", "Move").await;
        page.see("dialog", "Move plan.txt").await;
        page.check("moving").await;
        page.click("button", "Cancel").await;
        choose(&page, "plan.txt", "Delete").await;
        page.gone("link", "plan.txt").await;
        page.read("plan.txt is in the trash.").await;
        assert_eq!(s.names(&s.folder.id).await, ["Pictures"]);
        page.click("button", "Undo").await;
        page.see("link", "plan.txt").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_file_is_uploaded_from_the_browser() {
    live(async |s| {
        let file = s.write("from browser.txt", b"sent");
        let (_site, page) = open(s, Scheme::Dark).await;
        page.click("button", "Upload").await;
        page.see("dialog", "Upload").await;
        page.check("uploading").await;
        keep(&page, "upload-dark").await;
        page.choose("upload-files", &file).await;
        page.click("button", "Start upload").await;
        page.see("link", "from browser.txt").await;
        keep(&page, "folder-dark").await;
        transfers(&page).await;
        page.see("heading", "from browser.txt").await;
        page.check("transfers").await;

        s.write("Trip/Inner/a.txt", b"a");
        s.write("Trip/b.txt", b"b");
        enter(s, &page).await;
        page.click("button", "Upload").await;
        page.see("dialog", "Upload").await;
        page.choose("upload-folder", &s.local.path().join("Trip"))
            .await;
        page.click("button", "Start upload").await;
        page.click("button", "Trip").await;
        page.see("heading", "Trip").await;
        page.click("button", "Inner").await;
        page.see("link", "a.txt").await;

        // Dragged in, into the folder that is open.
        page.drop_in(&[&s.write("dropped.txt", b"dropped")]).await;
        page.see("link", "dropped.txt").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_link_is_made() {
    live(async |s| {
        s.file(&s.folder.id, "notes.txt", "first").await;
        let (_site, page) = open(s, Scheme::Light).await;
        choose(&page, "notes.txt", "Share").await;
        page.see("dialog", "Share notes.txt").await;
        page.click("switch", "Anyone with the link").await;
        page.see("button", "Copy link").await;
        page.check("sharing").await;
        keep(&page, "share-light").await;
        page.click("button", "Stop sharing").await;
        page.see("dialog", "Stop sharing notes.txt?").await;
        page.check("stopping").await;
        page.press("Escape").await;
        choose(&page, "notes.txt", "Share").await;
        page.see("button", "Copy link").await;
        page.click("switch", "Anyone with the link").await;
        // `gone` would wait until the question itself is closed.
        let no_link = "![...document.querySelectorAll('button')]
            .some((button) => button.innerText.includes('Copy link'))";
        page.until("no link to copy", no_link).await;
        page.click("button", "Close").await;
    })
    .await;
}

/// Waits until these names are on the page in this order.
async fn in_order(page: &Page, names: &[&str]) {
    let names = serde_json::json!(names);
    let script = format!(
        "(() => {{ const rows = [...document.querySelectorAll('.item .name > :first-child')]
            .map((row) => row.innerText);
        return JSON.stringify(rows) === JSON.stringify({names}); }})()"
    );
    page.until(&format!("the order {names}"), &script).await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn several_files_are_used_together() {
    live(async |s| {
        let folder = &s.folder.id;
        s.file(folder, "a.txt", "a").await;
        s.file(folder, "b.txt", "bbbb").await;
        s.file(folder, "c.txt", "cc").await;
        let (_site, page) = open(s, Scheme::Dark).await;
        page.click("button", "New folder").await;
        page.write("textbox", "Name of the folder", "Letters").await;
        page.click("button", "Make folder").await;
        page.see("button", "Letters").await;

        in_order(&page, &["Letters", "a.txt", "b.txt", "c.txt"]).await;
        page.click("button", "Size").await;
        in_order(&page, &["Letters", "b.txt", "c.txt", "a.txt"]).await;
        page.click("button", "Changed").await;
        page.click("button", "Name").await;

        page.click("checkbox", "Select all").await;
        page.read("4 selected").await;
        page.check("several items").await;
        keep(&page, "several-dark").await;
        page.click("button", "Clear").await;
        page.gone("button", "Clear").await;
        page.click("checkbox", "Select a.txt").await;
        page.click("checkbox", "Select b.txt").await;
        page.read("2 selected").await;
        let link = page.attribute("link", "Download", "href").await;
        assert_eq!(link.expect("an address").matches("item=").count(), 2);

        page.click("button", "Copy").await;
        page.see("dialog", "Copy 2 items").await;
        page.click("button", "Letters").await;
        page.read("No folders in it.").await;
        page.check("copying").await;
        page.click("button", "Copy here").await;
        let letters = s.hub.place(&s.path("/Letters")).await.expect("is there");
        let letters = &letters.item.id;
        soon("both are copied", async || {
            s.names(letters).await == ["a.txt", "b.txt"]
        })
        .await;

        page.click("checkbox", "Select a.txt").await;
        page.read("1 selected").await;
        page.click("checkbox", "Select c.txt").await;
        page.read("2 selected").await;
        page.click("button", "Delete").await;
        page.gone("link", "c.txt").await;
        in_order(&page, &["Letters", "a.txt"]).await;

        // To the folder above, and back.
        page.click("button", "Letters").await;
        page.see("heading", "Letters").await;
        page.click("checkbox", "Select all").await;
        page.read("2 selected").await;
        page.click("button", "Move").await;
        page.see("dialog", "Move 2 items").await;
        page.click("button", "Back").await;
        page.click("button", &s.folder.name).await;
        page.click("button", "Move here").await;
        // One of them has a name that is taken there.
        page.read("something called a.txt").await;
        page.check("a move that half worked").await;
        page.click("button", "Skip").await;
        page.read("a.txt is left out.").await;
        assert_eq!(s.names(letters).await, ["a.txt"]);
        page.click("button", &s.folder.name).await;
        in_order(&page, &["Letters", "a.txt", "b.txt"]).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_trash_gives_back_and_deletes() {
    live(async |s| {
        let names = [new_word(), new_word(), new_word()].map(|word| format!("{word}.txt"));
        let mut ids = Vec::new();
        for name in &names {
            ids.push(s.file(&s.folder.id, name, "x").await.id);
        }
        s.files.trash(&ids).await.expect("trashes");
        let (_site, page) = open(s, Scheme::Light).await;
        page.click("button", "Trash").await;
        page.see("heading", "Trash").await;
        page.click("button", &format!("More for {}", names[0]))
            .await;
        page.see("button", "Restore").await;
        page.check("something in the trash").await;
        page.click("button", "Restore").await;
        page.gone("button", &names[0]).await;
        assert_eq!(s.names(&s.folder.id).await, [names[0].clone()]);

        for name in &names[1..] {
            page.click("checkbox", &format!("Select {name}")).await;
        }
        page.read("2 selected").await;
        page.click("button", "Delete forever").await;
        page.see("dialog", "Delete 2 items forever?").await;
        page.read(&names[2]).await;
        page.check("deleting forever").await;
        page.press("Escape").await;
        page.see("button", &names[1]).await;
        page.click("button", "Delete forever").await;
        page.see("dialog", "Delete 2 items forever?").await;
        // The one on the page behind can't be used now.
        page.click("button", "Delete forever").await;
        page.gone("button", &names[1]).await;
        page.gone("button", &names[2]).await;
        let left = s.files.trashed().await.expect("lists");
        assert!(!left.iter().any(|item| ids.contains(&item.id)));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn one_file_has_every_action() {
    live(async |s| {
        s.make("Letters").await;
        let file = s.file(&s.folder.id, "notes.txt", "hello").await;
        s.picture("dot.png").await;
        let (_site, page) = open(s, Scheme::Dark).await;
        choose(&page, "notes.txt", "Details").await;
        page.see("dialog", "notes.txt").await;
        page.read("Only you").await;
        page.read(&format!("{} / {}", s.account.title(), s.folder.name))
            .await;
        page.click("button", "Show the checksum").await;
        page.read("aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d").await;
        page.check("details").await;
        keep(&page, "details-dark").await;
        page.click("button", "Close").await;

        // Beside the original, a copy gets a number.
        choose(&page, "notes.txt", "Copy").await;
        page.see("dialog", "Copy notes.txt").await;
        page.click("button", "Copy here").await;
        page.see("link", "notes (2).txt").await;
        choose(&page, "notes (2).txt", "Move").await;
        page.see("dialog", "Move notes (2).txt").await;
        page.click("button", "Letters").await;
        page.read("No folders in it.").await;
        page.click("button", "Move here").await;
        page.gone("link", "notes (2).txt").await;
        in_order(&page, &["Letters", "dot.png", "notes.txt"]).await;

        // Tiles show the thumbnail, or the kind of file.
        page.click("button", "Grid").await;
        let loaded = "document.querySelector('.tile .picture img')?.naturalWidth === 1";
        page.until("the thumbnail", loaded).await;
        keep(&page, "grid-dark").await;
        page.click("button", "List").await;

        // Without a link, "Copy link" leads to where one is made.
        choose(&page, "notes.txt", "Copy link").await;
        page.see("dialog", "Share notes.txt").await;
        page.read("There is no link yet.").await;
        page.click("switch", "Anyone with the link").await;
        page.click("button", "Copy link").await;
        page.read("The link is copied.").await;
        page.click("button", "Close").await;
        choose(&page, "notes.txt", "Details").await;
        page.read("You and anyone with the link").await;
        page.click("button", "Close").await;
        choose(&page, "notes.txt", "Copy link").await;
        page.read("The link is copied.").await;
        assert!(s.files.item(&file.id).await.expect("asks").shared);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_are_shown_by_their_kind() {
    live(async |s| {
        s.picture("dot.png").await;
        s.file(&s.folder.id, "page.html", "<h1>A page</h1>").await;
        s.file(&s.folder.id, "data.bin", "0").await;
        let (_site, page) = open(s, Scheme::Light).await;
        // What a browser can show opens in a tab, and the rest is saved.
        for (name, is_shown) in [("dot.png", true), ("page.html", true), ("data.bin", false)] {
            page.see("link", name).await;
            let address = page.attribute("link", name, "href").await;
            let address = address.expect("an address");
            assert_eq!(address.contains("show=1"), is_shown, "{name}");
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_link_gets_a_password_and_an_end() {
    live(async |s| {
        let trip = s.make("Trip").await;
        let (_site, page) = open(s, Scheme::Dark).await;
        choose(&page, "Trip", "Share").await;
        page.click("switch", "Anyone with the link").await;
        page.see("button", "Save link settings").await;
        page.set("combobox", "Link allows", "Edit").await;
        page.write("textbox", "Password", "a test word").await;
        let week = std::time::SystemTime::now() + Duration::from_hours(7 * 24);
        let day = week
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970");
        let day = app_ui::words::day(day.as_secs());
        page.set("Date", "Ends on", &day).await;
        page.click("button", "Save link settings").await;
        page.read("The link is changed.").await;
        page.check("a link's settings").await;
        let link = s.files.sharing(&trip.id).await.expect("asks").link;
        let link = link.expect("a link");
        assert_eq!(
            (link.role, link.password.as_deref()),
            (Role::Edit, Some("a test word"))
        );
        assert_eq!(app_ui::words::day(link.ends.expect("an end")), day);

        page.click("button", "Close").await;
        page.click("button", "Shared").await;
        page.see("heading", "Shared by me").await;
        choose(&page, "Trip", "Share").await;
        page.click("button", "Stop sharing").await;
        page.see("dialog", "Stop sharing Trip?").await;
        page.click("button", "Stop sharing").await;
        page.read("Only you can open it now.").await;
        assert!(!s.files.item(&trip.id).await.expect("asks").shared);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_saved_link_is_shown_and_forgotten() {
    live(async |s| {
        let already = s.files.saved_links().await.expect("lists");
        let settings = LinkSettings {
            role: Role::View,
            password: None,
            ends: None,
        };
        let link = s.files.set_link(&s.folder.id, &settings).await;
        let link = link.expect("makes a link");
        let id = s.maker.save_link(&link.url, "").await;
        let (_site, page) = open(s, Scheme::Light).await;
        page.click("button", "Shared").await;
        page.see("heading", "Saved links").await;
        page.read(&s.folder.name).await;
        page.check("shared with me").await;
        // "Forget" of another one is not this test's to use.
        if already.is_empty() {
            page.click("button", "Forget").await;
            page.read("The link is off the list.").await;
        } else {
            eprintln!("NOT TESTED: \"Forget\", because there are other saved links");
            s.files.remove_saved_link(&id).await.expect("forgets");
        }
        let left = s.files.saved_links().await.expect("lists");
        assert!(!left.iter().any(|link| link.id == id));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn versions_are_shown_and_restored() {
    live(async |s| {
        let file = s.file(&s.folder.id, "notes.txt", "the first text").await;
        let new = s
            .files
            .upload_version(&file.id, content("the second text"))
            .await;
        new.expect("uploads");
        let versions = s.files.versions(&file.id).await.expect("lists");
        let (_site, page) = open(s, Scheme::Dark).await;
        choose(&page, "notes.txt", "Version history").await;
        page.see("dialog", "Version history of notes.txt").await;
        page.read("Current").await;
        page.check("versions").await;
        keep(&page, "versions-dark").await;
        // Newest first: the first link is for the current one.
        for (label, shows) in [("Open", true), ("Download", false)] {
            let link = page.attribute("link", label, "href").await;
            let link = link.expect("an address");
            assert!(link.contains(versions[0].id.trim_end_matches('=')));
            assert_eq!(link.contains("show=1"), shows);
        }
        let old = &described::version_times(&versions)[1];
        page.click("button", &format!("Restore the version of {old}"))
            .await;
        page.read("Restored.").await;
        assert_eq!(s.text(&file.id).await, "the first text");
        page.click("button", "Close").await;
        page.gone("dialog", "Version history of notes.txt").await;
    })
    .await;
}

/// Only with no other computer in the account: the buttons of one can't be told
/// from those of another.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_computer_is_renamed_and_removed_on_the_page() {
    live(async |s| {
        if !s.files.computers().await.expect("lists").is_empty() {
            eprintln!("NOT TESTED: the page's buttons, because the account has computers");
            return;
        }
        let name = format!("Connectivity test {}", new_word());
        s.maker
            .with_computer(&name, async |_| {
                let (_site, page) = open(s, Scheme::Light).await;
                page.click("button", &s.account.name).await;
                page.click("button", "Computers").await;
                page.see("heading", "Computers").await;
                page.see("button", &name).await;
                // Nothing has synced it: the test made it.
                page.read("Not known when it synced").await;
                page.check("computers").await;
                keep(&page, "computers-light").await;
                page.click("button", &name).await;
                page.see("heading", &name).await;
                page.read("This folder is empty.").await;
                page.click("button", "Computers").await;
                choose(&page, &name, "Rename computer").await;
                page.see("dialog", "Rename computer").await;
                page.check("renaming a computer").await;
                let new = format!("{name} renamed");
                page.write("textbox", "New name", &new).await;
                page.click("button", "Rename").await;
                page.see("button", &new).await;
                choose(&page, &new, "Remove computer").await;
                page.see("dialog", &format!("Remove {new}?")).await;
                page.check("removing a computer").await;
                page.click("button", "Remove computer").await;
                page.read("No computer syncs its folders").await;
            })
            .await;
    })
    .await;
}

/// Uploads a file through the page.
async fn upload(page: &Page, file: &std::path::Path) {
    page.click("button", "Upload").await;
    page.see("dialog", "Upload").await;
    page.choose("upload-files", file).await;
    page.click("button", "Start upload").await;
    page.gone("dialog", "Upload").await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_taken_name_is_asked_about() {
    live(async |s| {
        let old = s.file(&s.folder.id, "a.txt", "old").await;
        let new = s.write("a.txt", b"new");
        let (_site, page) = open(s, Scheme::Light).await;
        page.click("button", "Upload").await;
        page.click("button", "Start upload").await;
        page.read("Choose a file or a folder first.").await;
        page.press("Escape").await;

        upload(&page, &new).await;
        page.see("dialog", "The name is taken").await;
        page.check("a taken name").await;
        keep(&page, "taken-light").await;
        page.click("button", "Skip").await;
        page.read("a.txt is left out.").await;
        assert_eq!(s.text(&old.id).await, "old");
        upload(&page, &new).await;
        page.see("dialog", "The name is taken").await;
        page.click("button", "Keep both").await;
        page.see("link", "a (2).txt").await;
        upload(&page, &new).await;
        page.see("dialog", "The name is taken").await;
        page.click("button", "New version").await;
        page.gone("dialog", "The name is taken").await;
        soon("the new version is there", async || {
            s.text(&old.id).await == "new"
        })
        .await;

        // What went wrong is said on the page, with the way to the transfers.
        page.click("button", "New folder").await;
        page.write("textbox", "Name of the folder", "a/b").await;
        page.press("Enter").await;
        page.read("The name can't be empty or contain a slash.")
            .await;
        page.check("a problem").await;
        page.click("button", "Show transfers").await;
        page.see("heading", "Transfers").await;

        // Whoever closes the question finds it again under Transfers.
        page.click("button", "Clear finished").await;
        page.read("What is on its way appears here.").await;
        enter(s, &page).await;
        upload(&page, &new).await;
        page.see("dialog", "The name is taken").await;
        page.focused("The name is taken").await;
        page.press("Escape").await;
        transfers(&page).await;
        page.read("Failed").await;
        page.see("button", "New version").await;
        page.see("button", "Skip").await;
        page.check("a failed transfer").await;
        page.click("button", "Keep both").await;
        soon("both are there", async || {
            s.names(&s.folder.id).await == ["a (2).txt", "a (3).txt", "a.txt"]
        })
        .await;
    })
    .await;
}

/// How much of the only transfer on the page has arrived, in percent.
async fn arrived(page: &Page) -> u32 {
    let text = page.text().await;
    let words: Vec<&str> = text.split_whitespace().collect();
    let percent = words.windows(2).find(|two| two[1].starts_with("percent"));
    percent.and_then(|two| two[0].parse().ok()).unwrap_or(0)
}

/// Waits for the only transfer on the page as long as it gets further, however
/// slow the line is.
async fn uploaded(page: &Page, name: &str) {
    const PATIENCE: Duration = Duration::from_secs(90);
    let mut last = (String::new(), Instant::now());
    loop {
        let text = page.text().await;
        // Without the account's address, because this may be printed.
        let now: Vec<&str> = text
            .lines()
            .skip_while(|line| *line != name)
            .filter(|line| !line.trim().is_empty() && !line.contains('@'))
            .collect();
        if now.contains(&"Done") {
            return;
        }
        let now = now.join(" | ");
        assert!(!now.contains("Failed"), "{now}");
        if now != last.0 {
            println!("{now}");
            last = (now, Instant::now());
        }
        assert!(last.1.elapsed() < PATIENCE, "it stopped at: {}", last.0);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_transfer_is_paused_on_the_page() {
    live(async |s| {
        let big = s.write("big.bin", &vec![1; 60 * 1024 * 1024]);
        let (_site, page) = open(s, Scheme::Dark).await;
        upload(&page, &big).await;
        transfers(&page).await;
        page.click("button", "Pause").await;
        page.read("Paused at").await;
        page.see("progressbar", "Progress of big.bin").await;
        page.check("a paused transfer").await;
        keep(&page, "transfers-dark").await;
        page.click("button", "Go on").await;
        page.see("button", "Pause").await;
        page.click("button", "Cancel").await;
        page.read("Cancelled").await;
        assert!(s.names(&s.folder.id).await.is_empty());
        page.click("button", "Try again").await;
        // Paused on the way. What is being sent just then still arrives.
        // The first parts take long on a slow line.
        let since = Instant::now();
        while arrived(&page).await == 0 {
            assert!(since.elapsed() < Duration::from_mins(3), "nothing arrives");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        page.click("button", "Pause").await;
        page.read("Paused at").await;
        let (mut before, mut now) = (0, arrived(&page).await);
        for _ in 0..6 {
            tokio::time::sleep(Duration::from_secs(15)).await;
            (before, now) = (now, arrived(&page).await);
            if before == now {
                break;
            }
        }
        assert_eq!(before, now, "nothing more is sent");
        println!("it was held at {now} percent");
        assert!(now < 99, "it was sent before it could be held");
        page.click("button", "Go on").await;
        uploaded(&page, "big.bin").await;
        assert_eq!(s.names(&s.folder.id).await, ["big.bin"]);
        page.click("button", "Clear finished").await;
        page.read("What is on its way appears here.").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn views_of_all_accounts_have_the_file() {
    live(async |s| {
        let name = format!("{}.txt", new_word());
        s.file(&s.folder.id, &name, "x").await;
        soon("it is found", async || {
            let found = s.files.search(&name).await.expect("searches");
            !found.is_empty()
        })
        .await;
        let (_site, page) = open(s, Scheme::Light).await;
        let web = page.attribute("link", "Open in browser", "href").await;
        assert!(web.expect("a page").starts_with("https://drive.proton.me/"));
        page.click("button", "Recent").await;
        // The first time, every name is read. It must tell how far it is.
        page.read(" names so far").await;
        let start = Instant::now();
        while page.text().await.contains(" names so far") {
            assert!(start.elapsed() < Duration::from_mins(5), "still reading");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        eprintln!("Every name was read in {} s", start.elapsed().as_secs());
        page.see("heading", "Recent").await;
        page.see("link", &name).await;
        let field = "Search files in all accounts";
        page.write("searchbox", field, &name).await;
        page.see("heading", &format!("Search: {name}")).await;
        page.see("link", &name).await;
        page.write("searchbox", field, "").await;
        page.see("heading", "Recent").await;

        page.click("button", "Settings").await;
        page.read("Storage used").await;
        page.read("By files").await;
        page.see("progressbar", &format!("Storage of {}", s.account.title()))
            .await;
        page.check("settings").await;

        // A change from elsewhere is there after a refresh.
        enter(s, &page).await;
        page.see("link", &name).await;
        s.make("From elsewhere").await;
        page.click("button", "Refresh").await;
        page.see("button", "From elsewhere").await;
    })
    .await;
}
