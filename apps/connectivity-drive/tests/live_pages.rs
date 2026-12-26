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
use connectivity_drive::{LinkSettings, Role};

async fn open(s: &Live, scheme: Scheme) -> (Site, Page) {
    let site = s.site().await;
    let page = Page::open(site.link(), scheme).await;
    page.see("heading", "My files").await;
    page.click("button", &s.folder.name).await;
    page.see("heading", &s.folder.name).await;
    (site, page)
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
        page.see("button", "notes.txt").await;
        page.check("a folder").await;
        page.click("button", "notes.txt").await;
        page.read("What is in the notes").await;
        page.check("a file").await;
        keep(&page, "file-light").await;

        page.click("button", "More").await;
        page.see("button", "Rename").await;
        page.check("the menu").await;
        keep(&page, "menu-light").await;
        page.press("Escape").await;
        page.gone("button", "Rename").await;
        page.click("button", "More").await;
        page.click("button", "Rename").await;
        page.see("dialog", "Rename").await;
        page.check("renaming").await;
        page.write("textbox", "New name", "plan.txt").await;
        page.press("Enter").await;
        page.see("button", "plan.txt").await;

        page.click("button", "Grid").await;
        page.check("the grid").await;
        page.click("button", "List").await;
        page.click("button", "More").await;
        page.click("button", "Move to folder").await;
        page.see("dialog", "Move plan.txt").await;
        page.check("moving").await;
        page.click("button", "Cancel").await;
        page.click("button", "More").await;
        page.click("button", "Delete").await;
        page.gone("button", "plan.txt").await;
        assert_eq!(s.names(&s.folder.id).await, ["Pictures"]);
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
        page.see("button", "from browser.txt").await;
        page.click("button", "from browser.txt").await;
        page.read("sent").await;
        keep(&page, "file-dark").await;
        page.click("button", "Transfers").await;
        page.see("heading", "from browser.txt").await;
        page.check("transfers").await;

        s.write("Trip/Inner/a.txt", b"a");
        s.write("Trip/b.txt", b"b");
        page.click("button", "My files").await;
        page.click("button", &s.folder.name).await;
        page.see("heading", &s.folder.name).await;
        page.click("button", "Upload").await;
        page.see("dialog", "Upload").await;
        page.choose("upload-folder", &s.local.path().join("Trip"))
            .await;
        page.click("button", "Start upload").await;
        page.click("button", "Trip").await;
        page.see("heading", "Trip").await;
        page.click("button", "Inner").await;
        page.see("button", "a.txt").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_link_is_made_and_versions_are_shown() {
    live(async |s| {
        let file = s.file(&s.folder.id, "notes.txt", "first").await;
        let second = s.files.upload_version(&file.id, content("second")).await;
        second.expect("uploads");
        let (_site, page) = open(s, Scheme::Light).await;
        page.click("button", "notes.txt").await;
        page.click("button", "Share").await;
        page.see("heading", "Share notes.txt").await;
        page.click("switch", "Anyone with the link").await;
        page.see("button", "Copy link").await;
        page.check("sharing").await;
        keep(&page, "share-light").await;
        page.click("button", "Stop sharing").await;
        page.see("dialog", "Stop sharing notes.txt?").await;
        page.check("stopping").await;
        page.press("Escape").await;
        page.click("switch", "Anyone with the link").await;
        page.gone("button", "Copy link").await;

        page.click("button", "Go back").await;
        page.click("button", "notes.txt").await;
        page.click("button", "More").await;
        page.click("button", "Version history").await;
        page.see("heading", "Version history: notes.txt").await;
        page.check("versions").await;
        keep(&page, "versions-light").await;
        page.click("button", "Restore version").await;
        page.read("Restored.").await;
    })
    .await;
}

/// Waits until these names are on the page in this order.
async fn in_order(page: &Page, names: &[&str]) {
    let names = serde_json::json!(names);
    let script = format!(
        "(() => {{ const rows = [...document.querySelectorAll('section.list ul > li > button')]
            .map((row) => row.getAttribute('aria-label'));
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
        page.click("button", "New").await;
        page.click("button", "New folder").await;
        page.write("textbox", "Name of the folder", "Letters").await;
        page.click("button", "Make folder").await;
        page.see("button", "Letters").await;

        page.set("combobox", "Sort by", "Name").await;
        in_order(&page, &["Letters", "a.txt", "b.txt", "c.txt"]).await;
        page.set("combobox", "Sort by", "Size").await;
        in_order(&page, &["Letters", "b.txt", "c.txt", "a.txt"]).await;
        page.set("combobox", "Sort by", "Date changed").await;

        page.click("checkbox", "Select all").await;
        page.see("heading", "4 items selected").await;
        page.check("several items").await;
        keep(&page, "several-dark").await;
        page.click("button", "Select none").await;
        page.gone("heading", "4 items selected").await;
        page.click("checkbox", "Select a.txt").await;
        page.click("checkbox", "Select b.txt").await;
        page.see("heading", "2 items selected").await;
        let link = page.attribute("link", "Download", "href").await;
        assert_eq!(link.expect("an address").matches("item=").count(), 2);

        page.click("button", "Copy to folder or account").await;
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
        page.gone("heading", "2 items selected").await;
        page.click("checkbox", "Select c.txt").await;
        page.see("heading", "2 items selected").await;
        page.click("button", "Delete").await;
        page.gone("button", "c.txt").await;
        in_order(&page, &["Letters", "a.txt"]).await;

        // To the folder above, and back.
        page.click("button", "Letters").await;
        page.see("heading", "Letters").await;
        page.click("checkbox", "Select all").await;
        page.see("heading", "2 items selected").await;
        page.click("button", "Move to folder").await;
        page.see("dialog", "Move 2 items").await;
        page.click("button", "Back").await;
        page.click("button", &s.folder.name).await;
        page.click("button", "Move here").await;
        // One of them has a name that is taken there.
        page.read("1 of 2 did not work.").await;
        page.check("a move that half worked").await;
        page.click("button", "Close").await;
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
        // The button for all of it is there, and is never used.
        page.see(
            "button",
            &format!("Empty the trash of {}", s.account.title()),
        )
        .await;
        page.click("button", &names[0]).await;
        page.check("something in the trash").await;
        page.click("button", "Restore").await;
        page.gone("button", &names[0]).await;
        assert_eq!(s.names(&s.folder.id).await, [names[0].clone()]);

        page.click("button", "Deleted, all accounts").await;
        page.see("heading", "Deleted, all accounts").await;
        for name in &names[1..] {
            page.click("checkbox", &format!("Select {name}")).await;
        }
        page.see("heading", "2 items selected").await;
        page.click("button", "Delete forever").await;
        page.see("dialog", "Delete 2 items forever?").await;
        page.read(&names[2]).await;
        page.check("deleting forever").await;
        page.press("Escape").await;
        page.see("button", &names[1]).await;
        page.click("button", "Delete forever").await;
        page.see("dialog", "Delete 2 items forever?").await;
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
        page.click("button", "notes.txt").await;
        page.read("Place").await;
        page.click("button", "Show").await;
        page.read("aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d").await;
        let open = page.attribute("link", "Open", "href").await;
        assert!(open.expect("an address").contains("show=1"));

        page.click("button", "More").await;
        page.click("button", "Make a copy").await;
        page.see("button", "notes (2).txt").await;
        page.click("button", "notes (2).txt").await;
        page.see("heading", "notes (2).txt").await;
        page.click("button", "More").await;
        page.click("button", "Move to folder").await;
        page.see("dialog", "Move notes (2).txt").await;
        page.click("button", "Letters").await;
        page.read("No folders in it.").await;
        page.click("button", "Move here").await;
        page.gone("button", "notes (2).txt").await;

        page.set("combobox", "Sort by", "Name").await;
        in_order(&page, &["Letters", "dot.png", "notes.txt"]).await;
        page.click("button", "dot.png").await;
        page.see("heading", "dot.png").await;
        page.click("button", "Next file").await;
        page.see("heading", "notes.txt").await;
        page.click("button", "Previous file").await;
        page.see("heading", "dot.png").await;

        // Tiles show the thumbnail, or the kind of file.
        page.click("button", "Grid").await;
        let loaded = "document.querySelector('.tile .picture img')?.naturalWidth === 1";
        page.until("the thumbnail", loaded).await;
        keep(&page, "grid-dark").await;
        page.click("button", "List").await;

        // Without a link, "Copy link" leads to where one is made.
        page.click("button", "notes.txt").await;
        page.see("heading", "notes.txt").await;
        page.click("button", "More").await;
        page.click("button", "Copy link").await;
        page.see("heading", "Share notes.txt").await;
        page.read("There is no link yet.").await;
        page.click("switch", "Anyone with the link").await;
        page.click("button", "Copy link").await;
        page.read("The link is copied.").await;
        page.click("button", "Go back").await;
        page.click("button", "notes.txt").await;
        page.read("Anyone with the link").await;
        page.click("button", "More").await;
        page.click("button", "Copy link").await;
        page.read("The link is copied.").await;
        assert!(s.files.item(&file.id).await.expect("asks").shared);
    })
    .await;
}

/// A second of silence.
fn wav() -> Vec<u8> {
    let samples = [128_u8; 8000];
    let mut wav = b"RIFF".to_vec();
    wav.extend(8036_u32.to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(8000_u32.to_le_bytes());
    wav.extend(8000_u32.to_le_bytes());
    wav.extend([1, 0, 8, 0]);
    wav.extend(b"data");
    wav.extend(8000_u32.to_le_bytes());
    wav.extend(samples);
    wav
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_are_shown_by_their_kind() {
    live(async |s| {
        let folder = &s.folder.id;
        s.picture("dot.png").await;
        let upload = async |name: &str, bytes: Vec<u8>| {
            let content = connectivity_drive::Content {
                size: bytes.len() as u64,
                reader: Box::new(std::io::Cursor::new(bytes)),
                modified: std::time::SystemTime::now(),
            };
            let uploaded = s.files.upload(folder, name, content).await;
            uploaded.expect("uploads");
        };
        upload("beep.wav", wav()).await;
        upload("clip.webm", b"no real film".to_vec()).await;
        upload("paper.pdf", b"%PDF-1.4\n%%EOF".to_vec()).await;
        upload("page.html", b"<h1>A page</h1>".to_vec()).await;
        upload("data.bin", vec![0; 10]).await;
        let long = "long line\n".repeat(20_001);
        s.file(folder, "long.txt", &long).await;
        let (_site, page) = open(s, Scheme::Light).await;
        for (name, script) in [
            (
                "dot.png",
                "document.querySelector('.preview img')?.naturalWidth === 1",
            ),
            (
                "beep.wav",
                "document.querySelector('.preview audio')?.duration === 1",
            ),
            (
                "clip.webm",
                "document.querySelector('.preview video')?.error",
            ),
            (
                "paper.pdf",
                "document.querySelector('.preview iframe')?.title === 'paper.pdf'",
            ),
            // A page of someone's is only text here.
            (
                "page.html",
                "document.querySelector('.preview pre')?.innerText === '<h1>A page</h1>'",
            ),
        ] {
            page.click("button", name).await;
            page.see("heading", name).await;
            page.until(name, script).await;
            page.check(name).await;
        }
        page.click("button", "data.bin").await;
        page.read("There is no preview for this kind of file.")
            .await;
        page.click("button", "long.txt").await;
        page.read("The file is too large to show here.").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_link_gets_a_password_and_an_end() {
    live(async |s| {
        let trip = s.make("Trip").await;
        let (_site, page) = open(s, Scheme::Dark).await;
        page.click("button", "Trip").await;
        page.see("heading", "Trip").await;
        page.read("This folder is empty.").await;
        page.click("button", "Share").await;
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

        // Both lists of what is shared have it.
        page.click("button", "Shared by me").await;
        page.see("heading", "Shared by me").await;
        page.see("button", "Trip").await;
        page.click("button", "Shared, all accounts").await;
        page.see("heading", "Shared, all accounts").await;
        page.click("button", "Trip").await;
        page.see("heading", "Trip").await;
        page.click("button", "Share").await;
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
        page.click("button", "Shared with me").await;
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
        page.click("button", "notes.txt").await;
        page.click("button", "More").await;
        page.click("button", "Version history").await;
        page.see("heading", "Version history: notes.txt").await;
        // Newest first: the first button is for the current one.
        page.click("button", "Preview").await;
        page.read("the second text").await;
        page.check("a version").await;
        keep(&page, "versions-dark").await;
        let link = page.attribute("link", "Download", "href").await;
        assert!(
            link.expect("an address")
                .contains(versions[0].id.trim_end_matches('='))
        );
        page.click("button", "Restore version").await;
        page.read("Restored.").await;
        assert_eq!(s.text(&file.id).await, "the first text");
        page.click("button", "Go back").await;
        page.see("heading", &s.folder.name).await;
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
                page.click("button", "Computers").await;
                page.see("heading", &name).await;
                page.read("Synced").await;
                page.check("computers").await;
                keep(&page, "computers-light").await;
                page.click("button", "Show folders").await;
                page.read("This folder is empty.").await;
                page.click("button", "Computers").await;
                page.click("button", "Rename computer").await;
                page.see("dialog", "Rename computer").await;
                page.check("renaming a computer").await;
                let new = format!("{name} renamed");
                page.write("textbox", "New name", &new).await;
                page.click("button", "Rename").await;
                page.see("heading", &new).await;
                page.click("button", "Remove computer").await;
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
        page.read("a.txt is done.").await;
        assert_eq!(s.text(&old.id).await, "old");
        upload(&page, &new).await;
        page.see("dialog", "The name is taken").await;
        page.click("button", "Keep both").await;
        page.see("button", "a (2).txt").await;
        upload(&page, &new).await;
        page.see("dialog", "The name is taken").await;
        page.click("button", "New version").await;
        page.gone("dialog", "The name is taken").await;
        soon("the new version is there", async || {
            s.text(&old.id).await == "new"
        })
        .await;

        // What went wrong is said on the page, with the way to the transfers.
        page.click("button", "New").await;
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
        page.read("Uploads, downloads and copies appear here.")
            .await;
        page.click("button", "My files").await;
        page.click("button", &s.folder.name).await;
        page.see("heading", &s.folder.name).await;
        upload(&page, &new).await;
        page.see("dialog", "The name is taken").await;
        page.focused("The name is taken").await;
        page.press("Escape").await;
        page.click("button", "Transfers").await;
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
        page.click("button", "Transfers").await;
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
        uploaded(&page, "big.bin").await;
        assert_eq!(s.names(&s.folder.id).await, ["big.bin"]);
        page.click("button", "Clear finished").await;
        page.read("Uploads, downloads and copies appear here.")
            .await;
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
        page.click("button", "Recent, all accounts").await;
        page.see("heading", "Recent, all accounts").await;
        page.see("button", &name).await;
        let field = "Search files in all accounts";
        page.write("searchbox", field, &name).await;
        page.see("heading", &format!("Search: {name}")).await;
        page.click("button", &name).await;
        page.see("heading", &name).await;
        page.write("searchbox", field, "").await;
        page.see("heading", "Recent, all accounts").await;

        page.click("button", "Settings").await;
        page.read("Storage used").await;
        page.read("By files").await;
        page.see("progressbar", &format!("Storage of {}", s.account.title()))
            .await;
        page.check("settings").await;

        // A change from elsewhere is there after a refresh.
        page.click("button", "My files").await;
        page.click("button", &s.folder.name).await;
        page.see("button", &name).await;
        s.make("From elsewhere").await;
        page.click("button", "Refresh").await;
        page.see("button", "From elsewhere").await;
    })
    .await;
}
