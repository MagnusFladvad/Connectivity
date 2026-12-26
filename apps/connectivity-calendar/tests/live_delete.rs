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

use app_testkit::{Page, Scheme};
use common::{LINK, Live, ask, does, new_word, with_room};
use connectivity_calendar::Kind;
use connectivity_calendar::mcp::CalendarTools;
use serde_json::{Value, json};

/// The name of a new calendar.
fn new_name() -> String {
    format!("Connectivity test {}", new_word())
}

/// A country whose holidays the account doesn't have, with its only language.
async fn country(s: &Live) -> (String, String) {
    let before = s.calendars().await;
    let listed = s.service.holidays().await.expect("lists");
    let one = listed.iter().find(|one| {
        let same = listed.iter().filter(|other| other.country == one.country);
        same.count() == 1 && !before.iter().any(|old| old.name.contains(&one.country))
    });
    let one = one.expect("a country with one language");
    (one.country.clone(), one.language.clone())
}

/// The names of the calendars that aren't in `before`, and their kinds.
async fn added(s: &Live, before: &[String]) -> Vec<(String, Kind)> {
    let now = s.calendars().await.into_iter();
    now.filter(|one| !before.contains(&one.id.0))
        .map(|one| (one.name, one.kind))
        .collect()
}

async fn ids(s: &Live) -> Vec<String> {
    let all = s.calendars().await.into_iter();
    all.map(|one| one.id.0).collect()
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn the_terminal_makes_and_deletes_calendars() {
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

        let name = new_name();
        let id = s.says(&["follow", LINK, &name]).await;
        assert_eq!(added(s, &before).await, [(name, Kind::Followed)]);
        s.says(&["rm-calendar", id.trim(), "--yes"]).await;

        let (country, _) = country(s).await;
        s.says(&["add-holidays", &country, "--color", "Fern"]).await;
        let new = added(s, &before).await;
        assert_eq!((new.len(), new[0].1), (1, Kind::Holidays));
        s.says(&["rm-calendar", &new[0].0, "--yes"]).await;
        assert_eq!(added(s, &before).await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn an_assistant_makes_and_deletes_calendars() {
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

        let name = new_name();
        let follow = json!({ "link": LINK, "name": name });
        does(&tools, "follow_calendar", follow).await;
        assert_eq!(added(s, &before).await, [(name.clone(), Kind::Followed)]);
        delete(&json!(name)).await;

        let (country, language) = country(s).await;
        let add = json!({ "country": country, "language": language });
        does(&tools, "add_holidays", add).await;
        let new = added(s, &before).await;
        assert_eq!((new.len(), new[0].1), (1, Kind::Holidays));
        delete(&json!(new[0].0)).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, right after the password"]
async fn the_page_makes_and_deletes_calendars() {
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

        let name = new_name();
        page.click("button", "Subscribe from a link").await;
        page.write("textbox", "Link", LINK).await;
        page.write("textbox", "Name", &name).await;
        page.click("button", "Subscribe").await;
        page.see("checkbox", &name).await;
        page.click("button", &format!("Remove {name}")).await;
        page.see("dialog", "Remove calendar").await;
        page.click("button", "Remove").await;
        page.gone("checkbox", &name).await;

        let (country, language) = country(s).await;
        page.click("button", "Public holidays").await;
        page.set("combobox", "Country", &format!("{country}, {language}"))
            .await;
        page.click("button", "Add holidays").await;
        page.read("The holidays are added.").await;
        let new = added(s, &before).await;
        assert_eq!((new.len(), new[0].1), (1, Kind::Holidays));
        page.click("button", &format!("Remove {}", new[0].0)).await;
        page.click("button", "Remove").await;
        page.gone("checkbox", &new[0].0).await;
        assert_eq!(added(s, &before).await, []);
    })
    .await;
}
