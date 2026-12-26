//! The pages, as a person uses them in a browser, against the real Proton on
//! the test account (`docs/testing.md`). Every page is also checked for
//! accessibility.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]
#![allow(
    clippy::too_many_lines,
    reason = "a mail takes a while to arrive, so each is used for several checks"
)]

mod common;

use app_testkit::{Page, Scheme};
use common::{DOT, Live, file, live, soon};
use connectivity_mail::{Change, Kind, Mail, MailService, Person, Role, Sending, Where};

/// Clicks the first button outside the side whose text has these words: a mail
/// in a list, or a person that is offered.
async fn tap(page: &Page, words: &str) {
    let script = format!(
        "(() => {{ const found = [...document.querySelectorAll('main button')]
            .find((one) => one.innerText.includes('{words}'));
            found?.click(); return found; }})()"
    );
    page.until(words, &script).await;
}

/// Clicks the button for exactly one of several things.
async fn click_for(page: &Page, hint: &str) {
    let script = format!(
        "(() => {{ const found = document.querySelector('button[title=\"{hint}\"]');
            found?.click(); return found; }})()"
    );
    page.until(hint, &script).await;
}

/// Shows only the test's own mails, wherever they are.
async fn search(page: &Page, s: &Live) {
    // From a page without mails, so that no older list is taken for the new.
    page.click("button", "Search").await;
    page.see("heading", "Only show").await;
    page.write("searchbox", "Search mail in all accounts", &s.word)
        .await;
    page.see("heading", "Search results").await;
}

/// Opens one of them.
async fn open(page: &Page, s: &Live, subject: &str) {
    search(page, s).await;
    tap(page, subject).await;
    page.see("heading", subject).await;
}

/// One of the entries behind "More actions".
async fn more(page: &Page, entry: &str) {
    pick(page, "More actions", entry).await;
}

/// Uses an entry of a menu, and waits until the menu is out of the way.
async fn pick(page: &Page, menu: &str, entry: &str) {
    page.click("button", menu).await;
    page.click("button", entry).await;
    page.until(
        "the menu closes",
        "!document.querySelector('.menu .behind')",
    )
    .await;
}

/// Types into the formatted text of a mail, in front.
async fn type_text(page: &Page, text: &str) {
    let script = format!(
        "(() => {{ const text = document.getElementById('mail-text');
            if (!text) {{ return false; }}
            text.focus();
            getSelection().collapse(text, 0);
            return document.execCommand('insertText', false, '{text}'); }})()"
    );
    page.until("the text is typed", &script).await;
}

impl Live {
    /// Waits until a mail is as it should be.
    async fn becomes(&self, mail: &Mail, what: &str, is_so: impl Fn(&Mail) -> bool) {
        soon(what, async || is_so(&self.now(&mail.id).await)).await;
    }
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_mail_is_written_and_sent_in_the_page() {
    live(async |s| {
        s.mail
            .change_setting("undo-send", "20")
            .await
            .expect("sets");
        s.mail.change_setting("format", "rich").await.expect("sets");
        let me = &*s.own.email;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "New message").await;
        page.see("textbox", "Message text").await;
        page.check("a new message").await;
        page.click("button", "Send").await;
        page.read("Write who the mail is to first.").await;
        page.click("button", "Close").await;
        page.write("textbox", "To", me).await;
        page.write("textbox", "Subject", &s.named("Page")).await;
        page.read(&format!("{me}: end-to-end encrypted")).await;
        type_text(&page, "Hello, the plan is attached. ").await;
        page.click("button", "Send").await;
        page.see("dialog", "Send without a file?").await;
        page.check("a forgotten file").await;
        page.click("button", "Attach file").await;
        page.see("dialog", "Attach files").await;
        page.choose("attach-files", &s.write("plan.txt", b"the plan"))
            .await;
        page.click("button", "Add").await;
        page.see("group", "File plan.txt").await;
        page.gone("dialog", "Attach files").await;
        page.click("button", "Image").await;
        page.see("dialog", "Add an image to the text").await;
        page.choose("attach-files", &s.write("dot.png", DOT)).await;
        page.write("textbox", "Description", "A dot").await;
        page.click("button", "Add").await;
        page.until(
            "the image is in the text",
            "document.querySelector('#mail-text img')?.alt === 'A dot'",
        )
        .await;
        page.gone("dialog", "Add an image to the text").await;
        page.click("button", "Options").await;
        page.see("dialog", "Options for this message").await;
        page.check("the options").await;
        page.click("checkbox", "Ask for a read receipt").await;
        page.click("checkbox", "Attach my public key").await;
        page.click("button", "Done").await;
        page.click("button", "Save draft").await;
        page.read("The draft is saved.").await;
        page.click("button", "Minimize").await;
        page.see("heading", "All inboxes").await;
        page.click("button", &format!("Writing: {}", s.named("Page")))
            .await;
        page.click("button", "Send").await;
        page.read("Message sent from").await;
        page.click("button", "Undo").await;
        page.read("The message is a draft again.").await;

        page.click("button", "All drafts").await;
        tap(&page, &s.word).await;
        page.see("textbox", "Message text").await;
        page.read("Hello, the plan is attached.").await;
        page.see("group", "File plan.txt").await;
        page.until(
            "the image is there again",
            "document.querySelector('#mail-text img')?.src.startsWith('data:image/png')",
        )
        .await;
        page.check("a draft").await;
        page.click("button", "Send").await;
        page.read("Message sent from").await;
        let mail = s.arrived(&s.named("Page")).await;

        open(&page, s, &mail.subject).await;
        page.read("Hello, the plan is attached.").await;
        page.read("End-to-end encrypted, sender verified").await;
        page.until(
            "the image is shown",
            "document.querySelector('.text img[alt=\"A dot\"]')?.naturalWidth === 1",
        )
        .await;
        page.check("a mail with files").await;
        page.click("button", "Preview").await;
        page.click("button", "Close").await;
        page.see("link", "Download").await;
        page.click("button", "Trust key").await;
        page.read(&s.own.fingerprint).await;
        page.check("trusting a key").await;
        page.click("button", "Cancel").await;
        more(&page, "Save sender to contacts").await;
        page.read("Saved to contacts.").await;
        page.click("button", "Send receipt").await;
        page.read("The receipt is sent.").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_mail_is_answered_in_the_page() {
    live(async |s| {
        s.mail.change_setting("undo-send", "0").await.expect("sets");
        s.mail.change_setting("format", "rich").await.expect("sets");
        let mail = s.send("Question", "Are you there?").await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Dark).await;
        open(&page, s, &mail.subject).await;
        page.click("button", "Reply").await;
        type_text(&page, "Yes, I am. ").await;
        page.read("The message before is included below your text.")
            .await;
        page.check("an answer").await;
        page.write("textbox", "To", &s.own.email).await;
        let answer = s.named("Answer");
        page.write("textbox", "Subject", &answer).await;
        page.click("button", "Bold").await;
        page.click("button", "Send").await;
        page.read("Message sent from").await;
        s.arrived(&answer).await;
        s.becomes(&mail, "it is answered", |mail| mail.answered)
            .await;

        open(&page, s, &mail.subject).await;
        page.click("button", "Previous message").await;
        page.see("heading", &answer).await;
        page.click("button", "Next message").await;
        page.see("heading", &mail.subject).await;
        for button in ["Reply all", "Forward"] {
            open(&page, s, &mail.subject).await;
            page.click("button", button).await;
            page.see("textbox", "Message text").await;
            page.click("button", "Leave it out").await;
            page.gone("button", "Leave it out").await;
            page.click("button", "Discard draft").await;
            page.see("dialog", "Discard this draft?").await;
            page.check("discarding a draft").await;
            page.click("button", "Discard draft").await;
            page.read("The draft is deleted.").await;
        }

        page.click("button", "New message").await;
        page.write("textbox", "To", &s.own.email).await;
        page.write("textbox", "Subject", &s.named("Later")).await;
        page.click("button", "Send later").await;
        page.see("dialog", "Send later").await;
        page.check("sending later").await;
        page.set("InputTime", "Time", "09:00").await;
        page.set("Date", "Day", "2020-01-01").await;
        page.click("button", "Use this day and time").await;
        page.see("alert", "").await;
        page.click("button", "Tomorrow at 08:00").await;
        // It works with a paid plan. Without one, Proton says so.
        let works = "document.body.innerText.includes('will be sent later')";
        let refused = "document.body.innerText.includes('The message was not sent.')";
        page.until("an answer", &format!("{works} || {refused}"))
            .await;
        page.check("the answer").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_mail_is_sorted_in_the_page() {
    live(async |s| {
        let folder = s.make(Kind::Folder, "Folder", None).await;
        let folder = folder.expect("makes a folder");
        let label = s.make(Kind::Label, "Label", None).await;
        let label = label.expect("makes a label");
        let mail = s.send("Sorting", "Sort me").await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.see("heading", "All inboxes").await;
        page.see("button", &format!("Folder: {}", s.named("Folder")))
            .await;
        page.check("the inboxes").await;
        open(&page, s, &mail.subject).await;
        s.becomes(&mail, "it is read", |mail| !mail.unread).await;

        more(&page, "Star").await;
        page.read("Starred.").await;
        s.becomes(&mail, "it has a star", |mail| mail.is_in(Role::Starred))
            .await;
        more(&page, "Remove star").await;
        page.read("The star is gone.").await;
        more(&page, "Labels").await;
        page.see("dialog", "Labels for 1 message").await;
        page.check("the labels").await;
        page.click("checkbox", &s.named("Label")).await;
        page.click("button", "Save").await;
        page.read("The labels are saved.").await;
        s.becomes(&mail, "it has the label", |mail| {
            mail.folders.contains(&label)
        })
        .await;
        page.click("button", "Move").await;
        page.see("dialog", "Move 1 message").await;
        page.check("the folders").await;
        page.click("button", &s.named("Folder")).await;
        page.read("Moved to ").await;
        s.becomes(&mail, "it is in the folder", |mail| {
            mail.folders.contains(&folder)
        })
        .await;

        open(&page, s, &mail.subject).await;
        more(&page, "View headers").await;
        page.read("Subject:").await;
        page.check("the headers").await;
        page.click("button", "Close").await;
        page.click("button", "More actions").await;
        page.see("link", "Download headers").await;
        page.see("link", "Download message").await;
        page.press("Escape").await;
        // These are only looked at: they would report or block the account.
        for (entry, title) in [
            ("Report phishing", "Report phishing?"),
            ("Block sender", "Block"),
        ] {
            more(&page, entry).await;
            page.read(title).await;
            page.check(entry).await;
            page.click("button", "Cancel").await;
        }
        more(&page, "Filter messages like this").await;
        page.see("dialog", "New filter").await;
        page.click("button", "Cancel").await;
        more(&page, "Delete automatically").await;
        page.see("dialog", "Delete automatically").await;
        page.write("textbox", "Days from now", "0").await;
        page.click("button", "Turn on").await;
        page.read("Write a number of days from 1 to 730.").await;
        page.check("deleting automatically").await;
        page.click("button", "Cancel").await;
        more(&page, "Move to category").await;
        page.see("dialog", "Move 1 message to a category").await;
        page.check("the categories").await;
        page.click("button", "Cancel").await;
        // The browser's own window would stop the page.
        let noted = "(() => { window.print = () => { window.printed = true; }; return true; })()";
        page.until("printing is noted", noted).await;
        more(&page, "Print").await;
        page.until("it is printed", "window.printed").await;
        more(&page, "Mark as unread").await;
        page.read("Marked as unread.").await;
        s.becomes(&mail, "it is unread", |mail| mail.unread).await;

        for (button, says, role) in [
            ("Archive", "Archived.", Role::Archive),
            ("Move to inbox", "Moved to the inbox.", Role::Inbox),
        ] {
            open(&page, s, &mail.subject).await;
            // The side has an "Archive" too.
            tap(&page, button).await;
            page.read(says).await;
            s.becomes(&mail, says, |mail| mail.is_in(role)).await;
        }
        open(&page, s, &mail.subject).await;
        more(&page, "Move to spam").await;
        page.read("Moved to spam.").await;
        s.becomes(&mail, "it is in spam", |mail| mail.is_in(Role::Spam))
            .await;
        open(&page, s, &mail.subject).await;
        more(&page, "Not spam").await;
        page.read("Moved to the inbox.").await;
        s.becomes(&mail, "it is back", |mail| mail.is_in(Role::Inbox))
            .await;
        open(&page, s, &mail.subject).await;
        page.click("button", "Delete").await;
        s.becomes(&mail, "it is in the trash", |mail| mail.is_in(Role::Trash))
            .await;
        open(&page, s, &mail.subject).await;
        more(&page, "Delete forever").await;
        page.see("dialog", "Delete 1 message forever?").await;
        page.check("deleting for good").await;
        page.click("button", "Delete forever").await;
        soon("it is gone", async || s.mail.mail(&mail.id).await.is_err()).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn mails_are_found_in_the_page() {
    live(async |s| {
        // Two are enough to choose several, and cost less than sending them.
        let one = s.save(&s.draft("First", "1")).await;
        s.mail
            .add_file(&one, file("a.txt", b"a"))
            .await
            .expect("adds");
        s.save(&s.draft("Second", "2")).await;
        let (first, second) = (s.named("First"), s.named("Second"));
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Dark).await;
        search(&page, s).await;
        page.read(&first).await;
        page.read(&second).await;
        page.check("what is found").await;
        pick(&page, "Filter", "Has file: off").await;
        page.until(
            "only the one with a file",
            &format!(
                "document.querySelector('main').innerText.includes('{first}')
                    && !document.querySelector('main').innerText.includes('{second}')"
            ),
        )
        .await;
        pick(&page, "Filter (1)", "Has file: on").await;
        page.read(&second).await;
        page.click("button", "Newest first").await;
        page.see("button", "Oldest first").await;
        for (off, on) in [
            ("Unread: off", "Unread: on"),
            ("Starred: off", "Starred: on"),
        ] {
            pick(&page, "Filter", off).await;
            pick(&page, "Filter (1)", on).await;
        }
        page.read(&second).await;
        // Only the test's own mails are in the list.
        page.click("checkbox", "Select all").await;
        page.click("button", "Select none").await;
        page.gone("button", "Select none").await;
        page.click("checkbox", "Select all").await;
        page.read("2 messages selected").await;
        page.check("several mails").await;
        page.click("button", "Star").await;
        soon("both have a star", async || {
            let starred = s.find(Role::Starred, &first).await.is_some();
            starred && s.find(Role::Starred, &second).await.is_some()
        })
        .await;

        page.click("button", "Search").await;
        page.see("heading", "Only show").await;
        page.set("combobox", "Search in", &s.account.name).await;
        page.set("combobox", "Folder or label", "Drafts").await;
        page.set("combobox", "Address", &s.own.email).await;
        page.write("textbox", "Words in the subject", &second).await;
        page.click("checkbox", "Starred or flagged").await;
        page.click("checkbox", "Unread").await;
        page.click("checkbox", "Unread").await;
        page.check("the search").await;
        page.focus("textbox", "Words in the subject").await;
        page.press("Enter").await;
        page.see("heading", "Search results").await;
        page.read(&second).await;
        page.resize(320, 800).await;
        page.check("results on a small screen").await;
        page.resize(1280, 800).await;
        page.click("button", "Newsletters").await;
        page.see("heading", "Newsletters").await;
        page.check("the newsletters").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_settings_are_changed_in_the_page() {
    live(async |s| {
        s.mail
            .change_setting("undo-send", "10")
            .await
            .expect("sets");
        s.mail.change_setting("format", "rich").await.expect("sets");
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "Settings").await;
        page.see("heading", "Filters").await;
        page.check("the settings").await;
        page.set("combobox", "Undo send", "5 seconds").await;
        page.read("Saved.").await;
        soon("the setting is changed", async || {
            let settings = s.fresh().await.settings().await.expect("lists");
            settings
                .iter()
                .any(|one| one.id == "undo-send" && one.value == "5")
        })
        .await;

        let (folder, new) = (s.named("Folder"), s.named("New"));
        // With a folder there already, the new one could go inside it.
        let outer = s.make(Kind::Folder, "Outer", None).await;
        outer.expect("makes a folder");
        page.click("button", "Refresh").await;
        page.see("button", &format!("Folder: {}", s.named("Outer")))
            .await;
        page.click("button", "New folder").await;
        page.click("button", "Create folder").await;
        page.read("Write a name first.").await;
        page.write("textbox", "Name of the folder", &folder).await;
        page.set("combobox", "Inside", "No folder").await;
        page.check("a new folder").await;
        page.click("button", "Create folder").await;
        page.see("button", &format!("Folder: {folder}")).await;
        click_for(&page, &format!("Rename {folder}")).await;
        page.write("textbox", "Name of the folder", &new).await;
        page.click("button", "Rename").await;
        page.see("button", &format!("Folder: {new}")).await;
        click_for(&page, &format!("Delete {new}")).await;
        page.see("dialog", &format!("Delete the folder {new}?"))
            .await;
        page.check("deleting a folder").await;
        page.press("Escape").await;
        page.gone("dialog", &format!("Delete the folder {new}?"))
            .await;
        page.click("button", "New label").await;
        page.write("textbox", "Name of the label", &s.named("Label"))
            .await;
        page.click("button", "Create label").await;
        page.see("button", &format!("Label: {}", s.named("Label")))
            .await;

        let filter = s.named("Filter");
        page.click("button", "New filter").await;
        page.write("textbox", "Name of the filter", &filter).await;
        page.click("button", "Create filter").await;
        page.read("Write what the filter looks for.").await;
        page.write("textbox", "Subject contains", &s.word).await;
        page.click("button", "Create filter").await;
        page.read("Choose what the filter does.").await;
        page.click("checkbox", "Mark as read").await;
        page.click("checkbox", "One of these is enough").await;
        page.click("checkbox", &format!("Add the label {}", s.named("Label")))
            .await;
        page.set("combobox", "Move to", "Archive").await;
        page.check("a new filter").await;
        page.click("button", "Create filter").await;
        let ours = async || {
            let filters = s.mail.filters().await.expect("lists");
            filters.into_iter().find(|one| one.name == filter)
        };
        page.click("switch", &filter).await;
        soon("it is off", async || {
            ours().await.is_some_and(|one| !one.on)
        })
        .await;
        click_for(&page, &format!("Delete the filter {filter}")).await;
        page.gone("switch", &filter).await;
        assert_eq!(ours().await, None);

        let somebody = format!("{}@example.org", s.word);
        page.click("button", "Add a sender").await;
        page.write("textbox", "Address of the sender", &somebody)
            .await;
        page.set("combobox", "Mail from them", "Always to spam")
            .await;
        page.check("a rule").await;
        page.click("button", "Add").await;
        page.read(&somebody).await;
        click_for(&page, &format!("Remove the rule for {somebody}")).await;
        page.read("The rule is gone.").await;

        click_for(&page, &format!("Name and signature of {}", s.own.email)).await;
        page.write("textbox", "Name that others see", &s.named("Me"))
            .await;
        page.write("textbox", "Signature", "Greetings\nfrom a test")
            .await;
        page.check("an address").await;
        page.click("button", "Save").await;
        page.read(&s.named("Me")).await;
        page.click("button", "New message").await;
        page.read("from a test").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn pictures_from_elsewhere_wait_for_a_yes() {
    live(async |s| {
        s.mail
            .change_setting("remote-pictures", "off")
            .await
            .expect("sets");
        let mut draft = s.draft("Picture", "");
        draft.text = "<p>Look: <img alt=\"Rust\" \
            src=\"https://www.rust-lang.org/logos/rust-logo-32x32.png\"> \
            <a href=\"https://example.org/plan\">the plan</a></p>"
            .to_owned();
        draft.html = true;
        draft.to = vec![Person {
            name: String::new(),
            email: s.plus(),
        }];
        let id = s.save(&draft).await;
        let sent = s.mail.send(&id, &draft, &Sending::default()).await;
        sent.expect("sends");
        let mail = s.arrived(&draft.subject).await;
        s.change(&mail, &Change::Move(Where::Role(Role::Archive)))
            .await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Dark).await;
        open(&page, s, &mail.subject).await;
        page.read("Remote images are blocked").await;
        page.check("a blocked picture").await;
        page.click("button", "Load images").await;
        page.until(
            "the picture is shown",
            "document.querySelector('.text img[alt=\"Rust\"]')?.naturalWidth === 32",
        )
        .await;
        page.click("link", "the plan").await;
        page.see("button", "Copy link").await;
        page.see("link", "Open link").await;
        page.see("dialog", "Open this link?").await;
        page.read("https://example.org/plan").await;
        page.check("a link").await;
        page.click("button", "Cancel").await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_draft_is_formatted_in_the_page() {
    live(async |s| {
        s.mail.change_setting("format", "rich").await.expect("sets");
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "New message").await;
        page.write("textbox", "Subject", &s.named("Looks")).await;
        type_text(&page, "Words with looks. ").await;
        for (menu, entry) in [
            ("Font", "Serif"),
            ("Size", "Large"),
            ("Text color", "Blue"),
            ("Align", "Left"),
            ("Align", "Right"),
            ("Align", "Center"),
        ] {
            pick(&page, menu, entry).await;
        }
        for button in ["Italic", "Underline", "Strikethrough", "Bullet list"] {
            page.click("button", button).await;
        }
        page.click("button", "Link").await;
        page.see("dialog", "Link").await;
        page.click("button", "Add link").await;
        page.read("Write a whole address").await;
        page.write("textbox", "Address of the page", "https://example.org/x")
            .await;
        page.check("a new link").await;
        page.click("button", "Add link").await;
        page.until(
            "the link is there",
            "document.querySelector('#mail-text a')?.href === 'https://example.org/x'",
        )
        .await;
        page.click("button", "Attach file").await;
        page.see("dialog", "Attach files").await;
        page.choose("attach-files", &s.write("a.txt", b"a")).await;
        page.click("button", "Add").await;
        page.see("group", "File a.txt").await;
        page.gone("dialog", "Attach files").await;
        page.click("button", "Remove").await;
        page.gone("group", "File a.txt").await;

        page.click("button", "Options").await;
        page.click("checkbox", "Text runs from right to left").await;
        page.click("checkbox", "Text runs from right to left").await;
        page.click("checkbox", "Plain text, without formatting")
            .await;
        page.set("combobox", "Delete after", "1 day").await;
        page.write("textbox", "Password for readers of other services", "short")
            .await;
        page.write("textbox", "Hint for the password", "a test")
            .await;
        page.click("button", "Done").await;
        page.read("Use at least 8 characters.").await;
        page.check("a wrong password").await;
        page.write(
            "textbox",
            "Password for readers of other services",
            "long enough",
        )
        .await;
        page.click("button", "Done").await;
        let somebody = format!("{}@example.org", s.word);
        page.write("textbox", "To", &somebody).await;
        page.read(&format!("{somebody}: encrypted with the password"))
            .await;
        page.until(
            "the text is plain",
            "document.getElementById('plain-text')?.value.includes('Words with looks.')",
        )
        .await;
        page.check("plain text").await;
        // This one is never sent: nobody has the address.
        page.click("button", "Close").await;
        soon("the draft is saved", async || {
            s.find(Role::Drafts, &s.named("Looks")).await.is_some()
        })
        .await;
    })
    .await;
}
