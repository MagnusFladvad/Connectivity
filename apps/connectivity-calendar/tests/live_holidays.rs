//! Adding and removing public holidays with the app, against the real Proton on
//! the test account (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::sync::Arc;

use app_testkit::{Page, Scheme};
use common::{Live, added, does, ids, with_cleaning};
use connectivity_calendar::Kind;
use connectivity_calendar::mcp::CalendarTools;
use serde_json::json;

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

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_adds_and_removes_holidays() {
    with_cleaning(async |s| {
        let before = ids(s).await;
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
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_adds_and_removes_holidays() {
    with_cleaning(async |s| {
        let tools = CalendarTools::new(Arc::clone(&s.hub));
        let before = ids(s).await;
        let (country, language) = country(s).await;
        let add = json!({ "country": country, "language": language });
        does(&tools, "add_holidays", add).await;
        let new = added(s, &before).await;
        assert_eq!((new.len(), new[0].1), (1, Kind::Holidays));
        let calendar = json!({ "calendar": new[0].0 });
        does(&tools, "delete_calendar", calendar).await;
        assert_eq!(added(s, &before).await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_page_adds_and_removes_holidays() {
    with_cleaning(async |s| {
        let before = ids(s).await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "Settings").await;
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
