//! What an assistant can do, against the real Proton on the test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::sync::Arc;

use common::{ask, does, event, listed, live, new_word, these, time};
use connectivity_calendar::mcp::CalendarTools;
use connectivity_calendar::written_calendar;
use serde_json::json;

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_works_with_events() {
    live(async |s| {
        let tools = CalendarTools::new(Arc::clone(&s.hub));
        let accounts = does(&tools, "list_accounts", json!({})).await;
        assert_eq!(accounts[0]["address"], json!(s.account.email));
        let word = new_word();
        let made = json!({ "calendar": s.name(), "title": word, "start": "2027-03-02 09:00",
            "end": "2027-03-02 09:30", "zone": "Asia/Tokyo", "repeat": "month", "on": "weekday",
            "until": "2027-05-31", "alerts": ["10m"] });
        let made = does(&tools, "create_event", made).await;
        assert_eq!(made["start"], "2027-03-02T01:00:00+01:00");
        assert_eq!(made["zone"], "Asia/Tokyo");
        assert_eq!(
            made["repeats"],
            "Every month on the first Tuesday, until Mon 31 May 2027"
        );
        let days =
            json!({ "first": "2027-03-01", "last": "2027-06-30", "account": s.account.email });
        let answer = does(&tools, "list_events", days.clone()).await;
        let mine: Vec<_> = listed(&answer)
            .into_iter()
            .filter(|(title, _)| *title == word)
            .map(|(_, start)| start)
            .collect();
        // In summer Oslo is one hour nearer to Tokyo.
        assert_eq!(
            mine,
            [
                "2027-03-02T01:00:00+01:00",
                "2027-04-06T02:00:00+02:00",
                "2027-05-04T02:00:00+02:00"
            ]
        );
        let found = does(&tools, "search_events", json!({ "words": word })).await;
        assert_eq!(listed(&found).len(), 1);

        let id = made["id"].clone();
        let asked = ask(
            &tools,
            "change_event",
            json!({ "event": id, "note": "New" }),
        )
        .await;
        assert!(asked.expect_err("asks which").contains("repeats"));
        let change = json!({ "event": id, "scope": "all", "note": "New", "alerts": ["none"] });
        let changed = does(&tools, "change_event", change).await;
        assert_eq!(
            (&changed["note"], &changed["alerts"]),
            (&json!("New"), &json!([]))
        );
        let whole = does(&tools, "get_event", json!({ "event": id })).await;
        assert_eq!(whole["note"], "New");
        assert_eq!(whole["writable"], true);
        let page = whole["web_page"].as_str().expect("a link");
        assert!(page.starts_with("https://calendar.proton.me/"), "{page}");
        does(
            &tools,
            "delete_event",
            json!({ "event": id, "scope": "all" }),
        )
        .await;
        assert_eq!(s.march().await, []);
        let gone = ask(&tools, "get_event", json!({ "event": id })).await;
        assert!(gone.expect_err("is gone").contains("not there any more"));
        assert!(does(&tools, "list_invitations", json!({})).await["events"].is_array());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_works_with_calendars() {
    live(async |s| {
        let tools = CalendarTools::new(Arc::clone(&s.hub));
        let id = json!(s.id());
        let change = json!({ "calendar": id, "about": "Changed", "shown": true });
        does(&tools, "change_calendar", change).await;
        let answer = does(&tools, "list_calendars", json!({})).await;
        let all = answer["calendars"].as_array().expect("calendars");
        let one = all.iter().find(|one| one["id"] == id).expect("is there");
        assert_eq!(one["about"], "Changed");

        s.with_other_usual(async || {
            let usual = json!({ "calendar": id, "minutes": 90, "alerts": ["15m", "email:1h"],
                "whole_day_alerts": ["1d@09:00"] });
            does(&tools, "set_usual", usual).await;
            let usual = does(&tools, "get_usual", json!({ "calendar": id })).await;
            assert_eq!(usual["minutes"], 90);
            assert_eq!(usual["alerts"], json!(["15m", "email:1h"]));
            assert_eq!(usual["whole_day_alerts"], json!(["1d@09:00"]));

            // A new event is as long as is usual there.
            let new = json!({ "calendar": id, "title": "Walk", "start": "2027-03-03 10:00" });
            let made = does(&tools, "create_event", new).await;
            assert_eq!(made["end"], "2027-03-03T11:30:00+01:00");
            s.with_another(async |other| {
                let other_id = written_calendar(&s.account.id, &other.id);
                let there = async || s.between(&other.id, "2027-03-01", "2027-03-31").await;
                let to = json!({ "event": made["id"], "calendar": other_id });
                does(&tools, "copy_event", to.clone()).await;
                assert_eq!(s.march().await, these(&[("Walk", "03-03 10:00")]));
                does(&tools, "move_event", to).await;
                let twice = [("Walk", "03-03 10:00"), ("Walk", "03-03 10:00")];
                assert_eq!(there().await, these(&twice));
                assert_eq!(s.march().await, []);
            })
            .await;
        })
        .await;

        s.add(event(
            "Dinner",
            time("2027-03-05 19:00"),
            time("2027-03-05 21:00"),
        ))
        .await;
        let folder = s.local.path();
        let to = json!({ "calendar": id, "to": folder });
        let saved = does(&tools, "export_calendar", to).await;
        let file = json!({ "calendar": id, "file": saved["saved_as"] });
        let imported = does(&tools, "import_events", file).await;
        assert_eq!(imported["added"], 1);

        let before = s.calendars().await.into_iter().find(|one| one.is_default);
        let before = before.expect("there is one");
        does(&tools, "set_default_calendar", json!({ "calendar": id })).await;
        let now = s.calendar_now(&s.calendar.id).await.expect("is there");
        let back = s.service.set_default(&before.id).await;
        back.expect("the default is as it was");
        assert!(now.is_default);

        let listed = does(&tools, "list_holidays", json!({})).await;
        assert!(listed.as_array().expect("a list").len() > 20);
    })
    .await;
}
