//! Calendar with the installed Connectivity app, on the Proton test account
//! (`docs/testing.md`). Everything happens in a calendar that belongs to the
//! tests, which each test finds empty.

// Each test program uses its own part of this.
#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use accounts_client::{AccountInfo, App};
use app_mcp::Tools;
use app_testkit::{Alone, Page, Site};
use connectivity_calendar::mcp::CalendarTools;
use connectivity_calendar::{
    Backend, Calendar, CalendarId, CalendarService, Event, Hub, Kind, Moment, Settings, Shown, Tz,
    UsualChange, ui, words, written_calendar,
};
use futures_util::FutureExt;
use proton_testkit::{TestAccount, test_calendar, with_second_calendar};
use serde_json::{Value, json};
use tokio::process::Command;

/// Where the tests are, wherever the computer is.
pub const ZONE: Tz = Tz::Europe__Oslo;

/// A calendar for everyone, from its maker.
pub const LINK: &str = "https://calendar.google.com/calendar/ical/\
    en.norwegian%23holiday%40group.v.calendar.google.com/public/basic.ics";

/// The window, in a second run of this program.
pub const WINDOW: Alone = Alone {
    test: "common::be_the_window",
};

/// Not a test: [`WINDOW`] runs it.
#[tokio::test]
async fn be_the_window() {
    WINDOW.run(|| ui::program(Backend::default())).await;
}

/// The window's environment. Downloads go to a folder of the test, and nothing
/// opens on the user's desktop.
pub struct Window {
    pub home: PathBuf,
}

impl Window {
    pub fn new(home: &Path) -> Self {
        let config = home.join("config");
        std::fs::create_dir_all(&config).expect("makes");
        let downloads = home.join("Downloads");
        let set = format!("XDG_DOWNLOAD_DIR=\"{}\"\n", downloads.display());
        std::fs::write(config.join("user-dirs.dirs"), set).expect("writes");
        // Programs that only note what they were asked to open.
        for name in ["xdg-open", "connectivity"] {
            let note = home.join(format!("{name}.asked"));
            let script = format!("#!/bin/sh\necho \"asked: $1\" >'{}'\n", note.display());
            let program = home.join(name);
            std::fs::write(&program, script).expect("writes");
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(program, mode).expect("may run");
        }
        Self {
            home: home.to_owned(),
        }
    }

    pub fn command(&self) -> Command {
        let path = std::env::var("PATH").expect("a path");
        let mut command = WINDOW.command(&self.home);
        command
            .env("PATH", format!("{}:{path}", self.home.display()))
            .env("XDG_CONFIG_HOME", self.home.join("config"))
            .env("XDG_DATA_HOME", self.home.join("data"));
        command
    }

    /// What a program was asked to open, once it was.
    pub async fn asked(&self, name: &str) -> String {
        let note = self.home.join(format!("{name}.asked"));
        let read = || std::fs::read_to_string(&note).unwrap_or_default();
        soon("the program is asked", async || read().ends_with('\n')).await;
        let asked = read();
        let asked = asked.trim().strip_prefix("asked:").expect("a note");
        asked.trim().to_owned()
    }
}

/// The test's own places: one at Proton, one on this computer.
pub struct Live {
    pub hub: Arc<Hub>,
    pub account: AccountInfo,
    pub service: Arc<dyn CalendarService>,
    /// The test's calendar.
    pub calendar: Calendar,
    /// A folder on this computer.
    pub local: tempfile::TempDir,
}

/// Runs a test in a calendar of the tests, which the next one empties.
pub async fn live(test: impl AsyncFnOnce(&Live)) {
    let account = TestAccount::alone(App::Calendar).await;
    let id = CalendarId(test_calendar(&account).await.as_str().to_owned());
    let (hub, service, local) = opened(&account).await;
    let calendar = find(&*service, &id).await;
    let live = Live {
        hub,
        account: account.info,
        service,
        calendar: calendar.expect("the test calendar is there"),
        local,
    };
    test(&live).await;
}

/// Runs a test that makes and deletes calendars: right after the password, or
/// Proton refuses it. Deletes the calendars of other tests before it, to have
/// room, and what this one left.
pub async fn with_room(test: impl AsyncFnOnce(&Live)) {
    let account = TestAccount::alone(App::Calendar).await;
    let (_, service, _local) = opened(&account).await;
    let listed = service.calendars().await.expect("lists the calendars");
    for one in listed.iter().filter(|one| is_test(one)) {
        let deleted = service.delete_calendar(&one.id, None).await;
        deleted.expect("a test calendar is deleted (only right after the password)");
    }
    with_cleaning(test).await;
}

/// Runs a test that adds calendars, and deletes what it left.
pub async fn with_cleaning(test: impl AsyncFnOnce(&Live)) {
    let account = TestAccount::alone(App::Calendar).await;
    let (hub, service, local) = opened(&account).await;
    let listed = service.calendars().await.expect("lists the calendars");
    let own = listed.into_iter().find(|one| !is_test(one) && one.writable);
    let live = Live {
        hub,
        account: account.info,
        service,
        calendar: own.expect("the account has a calendar of its own"),
        local,
    };
    let before = live.calendars().await;
    let outcome = AssertUnwindSafe(test(&live)).catch_unwind().await;
    for one in live.calendars().await {
        if !before.iter().any(|old| old.id == one.id) {
            let deleted = live.service.delete_calendar(&one.id, None).await;
            deleted.expect("what the test made is deleted");
        }
    }
    if let Err(panic) = outcome {
        resume_unwind(panic);
    }
}

/// The names of the calendars that aren't in `before`, and their kinds.
pub async fn added(s: &Live, before: &[String]) -> Vec<(String, Kind)> {
    let now = s.calendars().await.into_iter();
    now.filter(|one| !before.contains(&one.id.0))
        .map(|one| (one.name, one.kind))
        .collect()
}

/// The IDs of all calendars.
pub async fn ids(s: &Live) -> Vec<String> {
    let all = s.calendars().await.into_iter();
    all.map(|one| one.id.0).collect()
}

fn is_test(calendar: &Calendar) -> bool {
    calendar.name.starts_with("Connectivity test")
}

/// The test account in an app of its own, with a folder for it.
async fn opened(account: &TestAccount) -> (Arc<Hub>, Arc<dyn CalendarService>, tempfile::TempDir) {
    let local = tempfile::tempdir().expect("a folder");
    let settings = Settings {
        zone: Some(ZONE.name().to_owned()),
        ..Settings::default()
    };
    let hub = local.path().join("hub");
    for folder in [
        hub.clone(),
        local.path().join("window/data/connectivity/calendar"),
    ] {
        settings.write(&folder).expect("the settings are stored");
    }
    let hub = Arc::new(Hub::new(account.accounts.clone(), hub));
    let service = hub.service(&account.info.id).await;
    (hub, service.expect("the account opens"), local)
}

async fn find(service: &dyn CalendarService, id: &CalendarId) -> Option<Calendar> {
    let listed = service.calendars().await.expect("lists the calendars");
    listed.into_iter().find(|one| one.id == *id)
}

impl Live {
    /// Runs a part of a test with a second calendar.
    pub async fn with_another(&self, part: impl AsyncFnOnce(&Calendar)) {
        let account = TestAccount::alone(App::Calendar).await;
        let this = proton_calendar::CalendarId::new(&*self.calendar.id.0);
        with_second_calendar(&account, &this, async |id| {
            self.service.refresh().await.expect("sees it");
            let id = CalendarId(id.as_str().to_owned());
            let other = self.calendar_now(&id).await.expect("is there");
            part(&other).await;
        })
        .await;
    }

    /// Runs a part of a test that changes the usual choices of the test's
    /// calendar, which the other tests expect as Proton makes them.
    pub async fn with_other_usual(&self, part: impl AsyncFnOnce()) {
        let usual = self.service.usual(&self.calendar.id).await;
        let usual = usual.expect("reads the usual");
        let outcome = AssertUnwindSafe(part()).catch_unwind().await;
        let usual = UsualChange {
            minutes: Some(usual.minutes),
            alerts: Some(usual.alerts),
            day_alerts: Some(usual.day_alerts),
        };
        let back = self.service.set_usual(&self.calendar.id, &usual).await;
        back.expect("the usual is as it was");
        if let Err(panic) = outcome {
            resume_unwind(panic);
        }
    }

    /// Asks for what other programs changed: the app does it now and then, or
    /// with "Refresh".
    pub async fn look_again(&self) {
        self.service.refresh().await.expect("asks for changes");
    }

    /// The account's calendars as they are now.
    pub async fn calendars(&self) -> Vec<Calendar> {
        self.look_again().await;
        self.service.calendars().await.expect("lists the calendars")
    }

    /// A calendar as it is now.
    pub async fn calendar_now(&self, id: &CalendarId) -> Option<Calendar> {
        self.look_again().await;
        find(&*self.service, id).await
    }

    /// The test's calendar, as the user writes it.
    pub fn name(&self) -> &str {
        &self.calendar.name
    }

    /// The same, as a listing writes it.
    pub fn id(&self) -> String {
        written_calendar(&self.account.id, &self.calendar.id)
    }

    /// Adds an event to the test's calendar.
    pub async fn add(&self, event: Event) {
        let added = self.service.create(&self.calendar.id, event).await;
        added.expect("adds an event");
    }

    /// What takes place in a calendar on these days, by title and start.
    pub async fn between(&self, id: &CalendarId, first: &str, last: &str) -> Vec<(String, String)> {
        self.look_again().await;
        let (first, last) = (day(first), day(last));
        let found = self.service.events(id, first, last, ZONE).await;
        let mut found: Vec<(String, String)> = found
            .expect("reads the events")
            .into_iter()
            .map(|entry| {
                let start = entry.event.start.seen_in(ZONE);
                (entry.event.title, start.format("%m-%d %H:%M").to_string())
            })
            .collect();
        found.sort_by(|one, other| (&one.1, &one.0).cmp(&(&other.1, &other.0)));
        found
    }

    /// The same in the test's calendar, all of March 2027.
    pub async fn march(&self) -> Vec<(String, String)> {
        self.between(&self.calendar.id, "2027-03-01", "2027-03-31")
            .await
    }

    /// One event of the test's calendar in March 2027, by its title.
    pub async fn shown(&self, title: &str) -> Shown {
        self.look_again().await;
        let (first, last) = (day("2027-03-01"), day("2027-03-31"));
        let found = self.service.events(&self.calendar.id, first, last, ZONE);
        let mut found = found.await.expect("reads the events");
        found.sort_by_key(|entry| entry.event.start.instant(ZONE));
        let entry = found.into_iter().find(|entry| entry.event.title == title);
        Shown {
            account: self.account.clone(),
            calendar: self.calendar.clone(),
            entry: entry.unwrap_or_else(|| panic!("there is no {title}")),
        }
    }

    /// The app's window, in a process of its own.
    pub async fn site(&self) -> Site {
        Site::start(&mut self.window().command()).await
    }

    /// The places of that window.
    pub fn window(&self) -> Window {
        Window::new(&self.local.path().join("window"))
    }

    /// What a button in the settings that adds something to the account says.
    pub fn more(&self, label: &str) -> String {
        format!("{label} in {}", self.account.title())
    }

    /// Unfolds a calendar in the settings, by its name.
    pub async fn unfold(&self, page: &Page, name: &str) {
        let all = self.calendars().await;
        let one = all.iter().find(|one| one.name == name).expect("is there");
        let button = format!("{name} {}", words::about(one));
        page.click("button", &button).await;
    }

    /// An assistant of this test.
    pub fn tools(&self) -> CalendarTools {
        CalendarTools::new(Arc::clone(&self.hub))
    }

    /// An assistant in another program, which knows nothing of this one.
    pub async fn other_tools(&self) -> CalendarTools {
        let account = TestAccount::alone(App::Calendar).await;
        let hub = Hub::new(account.accounts.clone(), self.local.path().join("hub"));
        CalendarTools::new(Arc::new(hub))
    }

    /// Writes a file on this computer.
    pub fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.local.path().join(name);
        std::fs::write(&path, text).expect("writes");
        path
    }
}

/// Calls a tool as an assistant does, through the protocol.
pub async fn ask(tools: &CalendarTools, tool: &str, arguments: Value) -> Result<Value, String> {
    let line = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments },
    });
    let answer = app_mcp::answer(tools as &dyn Tools, &line.to_string()).await;
    let answer = answer.expect("answers");
    let result = &answer["result"];
    let text = result["content"][0]["text"].as_str().expect("text");
    if result["isError"] == true {
        return Err(text.to_owned());
    }
    Ok(serde_json::from_str(text).expect("JSON"))
}

/// What a tool that works answers.
pub async fn does(tools: &CalendarTools, tool: &str, arguments: Value) -> Value {
    let answer = ask(tools, tool, arguments).await;
    answer.unwrap_or_else(|problem| panic!("{tool}: {problem}"))
}

/// Waits for something that happens a little later.
pub async fn soon(what: &str, is_so: impl AsyncFn() -> bool) {
    for _ in 0..15 {
        if is_so().await {
            return;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    panic!("not in time: {what}");
}

/// A word that nothing else in the account has.
pub fn new_word() -> String {
    format!("w{:08x}", rand::random::<u32>())
}

/// The titles and starts in a listing of a tool.
pub fn listed(answer: &Value) -> Vec<(&str, &str)> {
    let events = answer["events"].as_array().expect("events").iter();
    let text = |value: &'static str, one| -> &str {
        let one: &Value = one;
        one[value].as_str().expect("text")
    };
    events
        .map(|one| (text("title", one), text("start", one)))
        .collect()
}

pub fn day(text: &str) -> chrono::NaiveDate {
    text.parse().expect("a day")
}

/// A time in Oslo, such as "2027-03-10 18:00".
pub fn time(text: &str) -> Moment {
    let clock = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M");
    Moment::Time(clock.expect("a time"), ZONE)
}

/// An event with a name of its own in the world.
pub fn event(title: &str, start: Moment, end: Moment) -> Event {
    let mut event = Event::new(format!("{}@example.org", new_word()), start, end);
    title.clone_into(&mut event.title);
    event
}

/// Titles and starts, to compare with.
pub fn these(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(title, start)| ((*title).to_owned(), (*start).to_owned()))
        .collect()
}
