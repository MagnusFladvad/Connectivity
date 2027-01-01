//! Making and deleting calendars with the app, against the real Proton on the
//! test account (`docs/testing.md`). Proton lets an app delete calendars only
//! for about a minute after the password, and a free account has room for one
//! more. So these run right after signing in, and delete each calendar before
//! they make the next.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::sync::Arc;

use accounts_client::App;
use app_testkit::{Page, Scheme};
use common::{LINK, added, ask, does, ids, new_word, with_room};
use connectivity_calendar::Kind;
use connectivity_calendar::mcp::CalendarTools;
use proton_testkit::TestAccount;
use serde_json::{Value, json};

/// The name of a new calendar.
fn new_name() -> String {
    format!("Connectivity test {}", new_word())
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn followed_calendars_come_and_go_in_the_terminal() {
    with_room(async |s| {
        let before = ids(s).await;
        let name = new_name();
        let id = s.says(&["follow", LINK, &name]).await;
        assert_eq!(added(s, &before).await, [(name, Kind::Followed)]);
        s.says(&["rm-calendar", id.trim(), "--yes"]).await;
        assert_eq!(added(s, &before).await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn followed_calendars_come_and_go_in_the_assistant() {
    with_room(async |s| {
        let tools = CalendarTools::new(Arc::clone(&s.hub));
        let before = ids(s).await;
        let delete = async |id: &Value| {
            does(&tools, "delete_calendar", json!({ "calendar": id })).await;
            assert_eq!(added(s, &before).await, []);
        };
        let name = new_name();
        let follow = json!({ "link": LINK, "name": name });
        does(&tools, "follow_calendar", follow).await;
        assert_eq!(added(s, &before).await, [(name.clone(), Kind::Followed)]);
        delete(&json!(name)).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn followed_calendars_come_and_go_in_the_page() {
    with_room(async |s| {
        let before = ids(s).await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "Settings").await;
        let name = new_name();
        page.click("button", "Subscribe from a link").await;
        page.write("textbox", "Link", LINK).await;
        page.write("textbox", "Name", &name).await;
        page.click("button", "Subscribe").await;
        page.read("The calendar is there.").await;
        page.see("checkbox", &name).await;
        assert_eq!(added(s, &before).await, [(name.clone(), Kind::Followed)]);
        println!("ANSWER the page followed the link, under the name it was given");
        let (api, _) = TestAccount::alone(App::Calendar).await.proton().await;
        let scopes = api.scopes().await.expect("tells what the session may do");
        let is_unlocked = scopes.iter().any(|scope| scope == "locked");
        println!("ANSWER before removing it, has the scope locked: {is_unlocked}");
        page.click("button", &format!("Remove {name}")).await;
        page.see("dialog", "Remove calendar").await;
        page.click("button", "Remove").await;
        page.gone("checkbox", &name).await;
        assert_eq!(added(s, &before).await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn own_calendars_come_and_go_in_the_terminal() {
    with_room(async |s| {
        let before = ids(s).await;
        let name = new_name();
        let made = s
            .json(&[
                "new-calendar",
                &name,
                "--about",
                "By a test",
                "--color",
                "Fern",
            ])
            .await;
        assert!(made["id"].is_string());
        assert_eq!(added(s, &before).await, [(name.clone(), Kind::Own)]);
        s.says(&["rm-calendar", &name, "--yes"]).await;
        assert_eq!(added(s, &before).await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn own_calendars_come_and_go_in_the_assistant() {
    with_room(async |s| {
        let tools = CalendarTools::new(Arc::clone(&s.hub));
        let before = ids(s).await;
        let delete = async |id: &Value| {
            does(&tools, "delete_calendar", json!({ "calendar": id })).await;
            assert_eq!(added(s, &before).await, []);
        };
        let name = new_name();
        let new = json!({ "name": name, "about": "By a test", "color": "Fern" });
        let made = does(&tools, "create_calendar", new).await;
        assert_eq!(added(s, &before).await, [(name, Kind::Own)]);
        delete(&made["id"]).await;
        let gone = ask(&tools, "get_usual", json!({ "calendar": made["id"] })).await;
        gone.expect_err("is gone");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn own_calendars_come_and_go_in_the_page() {
    with_room(async |s| {
        let before = ids(s).await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "Settings").await;
        let name = new_name();
        page.click("button", "New calendar").await;
        page.write("textbox", "Name", &name).await;
        page.write("textbox", "Description", "By a test").await;
        page.set("combobox", "Color", "Fern").await;
        page.click("button", "Make calendar").await;
        page.see("checkbox", &name).await;
        page.click("button", &format!("Delete {name}")).await;
        page.click("checkbox", "Delete it with all its events")
            .await;
        page.click("button", "Delete for good").await;
        page.gone("checkbox", &name).await;
        assert_eq!(added(s, &before).await, []);
    })
    .await;
}
