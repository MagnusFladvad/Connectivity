//! Looks at every page with long names and several accounts, at the sizes that
//! windows have. The events are made up ([`Samples`]): this checks the layout,
//! and nothing about a service.

use std::sync::Arc;

use accounts_client::{Accounts, App};
use app_testkit::{Page, Scheme};
use app_ui::Platform;
use app_ui::web::{Options, Web};
use connectivity::TestService;

use crate::testing::{INVITED, SAMPLE_DAY, Samples, time};
use crate::{Backend, Event, Hub, Settings, words};

struct Setup {
    link: String,
    _service: TestService,
    _folder: tempfile::TempDir,
}

const ONE: &str = "LONGTESTACCOUNT@mail.example";
const TWO: &str = "somebody.else.entirely@mail.example";

async fn start(platform: Platform, is_new: bool) -> Setup {
    let folder = tempfile::tempdir().expect("a folder");
    let mut ids = Vec::new();
    for address in [ONE, TWO] {
        ids.push(TestService::add_account(folder.path(), address).await);
    }
    let service = TestService::start(folder.path());
    let accounts = Accounts::at(service.socket(), App::Calendar);
    let hub = Hub::new(accounts, folder.path().join("calendar"));
    for id in &ids {
        hub.put(id, Arc::new(Samples { is_new }));
    }
    let options = Options {
        address: ([127, 0, 0, 1], 0).into(),
        public: None,
        key_file: folder.path().join("key"),
    };
    let backend = Backend::with(hub);
    let program = super::program(backend).with(platform);
    let web = Web::bind(program, &options, axum::Router::new()).await;
    let web = web.expect("listens");
    let link = web.link().to_owned();
    tokio::spawn(web.run());
    Setup {
        link,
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

async fn walk(platform: Platform, scheme: Scheme) {
    let setup = start(platform, false).await;
    let page = Page::open(&setup.link, scheme).await;
    let name = |name: &str| format!("{platform:?}-{name}").to_lowercase();
    let in_one = |calendar: &str| format!("{calendar}, in {ONE} (Proton)");
    // The app shows it in the time zone of whoever runs this.
    let zone = Settings::read(&crate::files::data_folder()).zone();
    let event = Event::new(
        String::new(),
        time("2027-01-14 18:00"),
        time("2027-01-14 20:00"),
    );
    let when = words::when(&event, zone);
    let dinner = format!("Dinner, {when}, {}", in_one("Personal"));

    page.click("button", "Go to date").await;
    page.set("Date", "Date", SAMPLE_DAY).await;
    page.click("button", "Show").await;
    page.see("button", &dinner).await;
    look(&page, &name("month")).await;
    page.click("button", &dinner).await;
    page.see("heading", "Dinner").await;
    look(&page, &name("event")).await;
    page.click("button", "Delete").await;
    page.see("dialog", "Delete event").await;
    look(&page, &name("delete")).await;
    page.press("Escape").await;
    // Whoever is added gets an email, and the user sees that first.
    page.click("button", "Edit").await;
    page.see("heading", "Edit event").await;
    page.write("textbox", "Email address", "three@example.org")
        .await;
    page.click("button", "Add person").await;
    page.click("button", "Remove two@example.org").await;
    page.write("textbox", "Email address", "four@example").await;
    page.click("button", "Add person").await;
    look(&page, &name("people")).await;
    page.write("textbox", "Email address", "four@example.org")
        .await;
    page.click("button", "Save").await;
    page.see("dialog", "Save and tell people").await;
    look(&page, &name("tell")).await;
    page.press("Escape").await;
    page.click("button", "Cancel").await;
    page.click("button", &dinner).await;
    page.click("button", "Copy or move").await;
    page.see("dialog", "Copy or move").await;
    look(&page, &name("copy")).await;
    page.press("Escape").await;
    page.click("button", "Week").await;
    look(&page, &name("week-event")).await;
    page.click("button", "Close event").await;
    look(&page, &name("week")).await;
    page.click("button", "Work week").await;
    look(&page, &name("work-week")).await;
    page.click("button", "Day").await;
    look(&page, &name("day")).await;
    // A press where there is nothing adds an event there.
    let press = |what: &str| format!("(document.querySelector('{what}').click(), true)");
    let is = |value: &str| {
        format!("[...document.querySelectorAll('input')].some((one) => one.value === '{value}')")
    };
    let half_past_two = press(".slots > :nth-child(30)");
    page.until("an empty half hour", &half_past_two).await;
    page.see("heading", "New event").await;
    page.until("it starts then", &is("14:30")).await;
    page.until("on that day", &is(SAMPLE_DAY)).await;
    page.click("button", "Cancel").await;
    page.click("button", "Month").await;
    page.until("an empty day", &press(".month tbody td")).await;
    page.see("heading", "New event").await;
    page.until("on the day pressed", &is("2026-12-28")).await;
    page.click("button", "Cancel").await;

    page.click("button", "New event").await;
    page.see("heading", "New event").await;
    look(&page, &name("new")).await;
    page.click("button", "Cancel").await;
    page.write("searchbox", "Search events", "meeting").await;
    page.see("heading", "Search: meeting").await;
    look(&page, &name("search")).await;
    page.click("button", "Invitations 2").await;
    let invited = format!("Show in calendar {INVITED}");
    page.see("button", &invited).await;
    look(&page, &name("invitations")).await;
    page.click("button", &invited).await;
    page.see("heading", "Are you coming?").await;
    look(&page, &name("answer")).await;
    page.click("button", "Settings").await;
    page.see("button", &format!("Edit {}", in_one("Personal")))
        .await;
    look(&page, &name("settings")).await;
    page.click("button", &format!("Edit {}", in_one("Personal")))
        .await;
    page.see("dialog", "Edit calendar").await;
    look(&page, &name("calendar")).await;
    page.press("Escape").await;
    deletes(&page, &in_one("Personal"), name).await;
}

/// Deletes a calendar, with a password that is refused.
async fn deletes(page: &Page, calendar: &str, name: impl Fn(&str) -> String) {
    page.click("button", &format!("Delete {calendar}")).await;
    page.see("textbox", "Password").await;
    look(page, &name("password")).await;
    page.click_while_off("button", "Delete for good").await;
    page.write("textbox", "Password", "made up").await;
    page.click("button", "Delete for good").await;
    // It says so where the password is typed again, and keeps nothing.
    page.read("That password is not right.").await;
    let empty = "document.querySelector('input[type=password]').value === ''";
    page.until("the field is empty", empty).await;
    page.see("dialog", "Delete calendar").await;
    look(page, &name("wrong-password")).await;
}

/// Every new account starts without a calendar. The app says so, and leads to
/// the first one.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_without_a_calendar_lead_to_the_first_one() {
    let setup = start(Platform::Desktop, true).await;
    let page = Page::open(&setup.link, Scheme::Light).await;
    page.see("heading", "You have no calendar for your events yet")
        .await;
    page.see("button", &format!("New calendar in {ONE}")).await;
    look(&page, "new-account").await;
    // An event needs one first, and the user picks in which account.
    page.click("button", "New event").await;
    page.see("dialog", "New calendar").await;
    page.read("An event needs a calendar. Make one first.")
        .await;
    look(&page, "new-account-first").await;
    page.set("combobox", "Account", &format!("{TWO} (Proton)"))
        .await;
    page.click("button", "Cancel").await;
    page.click("button", &format!("New calendar in {TWO}"))
        .await;
    page.see("dialog", "New calendar").await;
    let given = "!document.querySelector('[role=dialog]').innerText.includes('Account')";
    page.until("it is for that account", given).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_fits_its_window() {
    walk(Platform::Web, Scheme::Light).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_of_the_window_fits_it() {
    walk(Platform::Desktop, Scheme::Dark).await;
}
