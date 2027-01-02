//! What an assistant can do, against the real Proton on the test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use common::{ask, does, event, listed, live, new_word, these, time};
use connectivity_calendar::written_calendar;
use serde_json::{Value, json};

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_works_with_events() {
    live(async |s| {
        let tools = s.tools();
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
        assert_eq!(
            (&whole["organizer"], &whole["people"]),
            (&json!(null), &json!([]))
        );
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
        let tools = s.tools();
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

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_changes_times_and_whole_days() {
    live(async |s| {
        let tools = s.tools();
        let made = json!({ "calendar": s.name(), "title": "Choir", "start": "2027-03-10 18:00",
            "end": "20:00", "where": "Storgata 1", "note": "Bring the notes",
            "alerts": ["30m", "email:1d"] });
        let made = does(&tools, "create_event", made).await;
        assert_eq!(made["end"], "2027-03-10T20:00:00+01:00");
        assert_eq!(made["alerts"], json!(["30m", "email:1d"]));
        // What isn't given stays, and so does its length.
        let change = json!({ "event": made["id"], "title": "Choir practice",
            "start": "2027-03-11 19:00" });
        let changed = does(&tools, "change_event", change).await;
        assert_eq!(changed["title"], "Choir practice");
        assert_eq!(changed["end"], "2027-03-11T21:00:00+01:00");
        assert_eq!(changed["where"], "Storgata 1");
        assert_eq!(changed["note"], "Bring the notes");

        let trip = json!({ "calendar": s.id(), "title": "Trip", "start": "2027-03-20",
            "end": "2027-03-22" });
        let trip = does(&tools, "create_event", trip).await;
        assert_eq!(trip["last_day"], "2027-03-22");
        does(&tools, "delete_event", json!({ "event": changed["id"] })).await;
        assert_eq!(s.march().await, these(&[("Trip", "03-20 00:00")]));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_changes_some_repeats() {
    live(async |s| {
        let tools = s.tools();
        let made = json!({ "calendar": s.name(), "title": "Run", "start": "2027-03-01 07:00",
            "repeat": "week", "on": "mon,thu", "times": 6 });
        let made = does(&tools, "create_event", made).await;
        let words = "Every week on Monday and Thursday, 6 times";
        assert_eq!(made["repeats"], words);
        let days = json!({ "first": "2027-03-01", "last": "2027-03-31" });
        let answer = does(&tools, "list_events", days).await;
        let all = answer["events"].as_array().expect("events").iter();
        let runs: Vec<_> = all.filter(|one| one["title"] == "Run").collect();
        assert_eq!(runs.len(), 6);
        let change = json!({ "event": runs[1]["id"], "title": "Swim", "scope": "this" });
        does(&tools, "change_event", change).await;
        for (at, scope) in [(2, "this"), (4, "later")] {
            let delete = json!({ "event": runs[at]["id"], "scope": scope });
            does(&tools, "delete_event", delete).await;
        }
        let left = [
            ("Run", "03-01 07:00"),
            ("Swim", "03-04 07:00"),
            ("Run", "03-11 07:00"),
        ];
        assert_eq!(s.march().await, these(&left));
        let delete = json!({ "event": runs[0]["id"], "scope": "all" });
        does(&tools, "delete_event", delete).await;
        assert_eq!(s.march().await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_renames_and_hides_a_calendar() {
    live(async |s| {
        let tools = s.tools();
        let here = async || {
            let answer = does(&tools, "list_calendars", json!({})).await;
            let all = answer["calendars"].as_array().expect("calendars").clone();
            let one = all.into_iter().find(|one| one["id"] == json!(s.id()));
            one.expect("is there")
        };
        let before = here().await;
        let second = format!("Connectivity test {}", new_word());
        let change = json!({ "calendar": s.name(), "name": second, "color": "Reef",
            "shown": false });
        does(&tools, "change_calendar", change).await;
        let after = here().await;
        assert_eq!(after["name"], json!(second));
        assert_eq!(after["shown"], json!(false));
        assert_ne!(after["color"], before["color"]);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_is_told_what_is_wrong() {
    live(async |s| {
        let tools = s.tools();
        let wrong = s.write("wrong.ics", "no calendar");
        let new = |more: Value| {
            let mut all =
                json!({ "calendar": s.name(), "title": "x", "start": "2027-03-10 18:00" });
            let fields = all.as_object_mut().expect("an object");
            fields.extend(more.as_object().expect("an object").clone());
            ("create_event", all)
        };
        for ((tool, arguments), said) in [
            (new(json!({ "start": "tomorrow" })), "tomorrow"),
            (
                new(json!({ "end": "17:00" })),
                "The event ends before it starts.",
            ),
            (new(json!({ "alerts": ["soon"] })), "soon"),
            (new(json!({ "zone": "Mars" })), "Mars"),
            (new(json!({ "color": "Mud" })), "Mud"),
            (
                (
                    "change_calendar",
                    json!({ "calendar": "no such one", "name": "x" }),
                ),
                "no such one",
            ),
            (
                ("add_holidays", json!({ "country": "Atlantis" })),
                "Atlantis",
            ),
            (
                (
                    "import_events",
                    json!({ "calendar": s.name(), "file": wrong }),
                ),
                "calendar file",
            ),
        ] {
            let error = ask(&tools, tool, arguments.clone()).await;
            let error = error.expect_err("is refused");
            assert!(error.contains(said), "{arguments}: {error}");
        }
        assert_eq!(s.march().await, []);
    })
    .await;
}
