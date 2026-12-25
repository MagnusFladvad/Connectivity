//! Calendar's commands against the real Proton, on the test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use common::{LINK, listed, live, new_word, these};
use serde_json::{Value, json};

/// An event's id in what a command answered.
fn id(answer: &Value) -> &str {
    answer["id"].as_str().expect("an id")
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_works_with_events() {
    live(async |s| {
        let made = s
            .json(&[
                "new",
                "--calendar",
                s.name(),
                "--title",
                "Choir",
                "--start",
                "2027-03-10 18:00",
                "--end",
                "20:00",
                "--where",
                "Storgata 1",
                "--note",
                "Bring the notes",
                "--alert",
                "30m",
                "--alert",
                "email:1d",
            ])
            .await;
        assert_eq!(made["start"], "2027-03-10T18:00:00+01:00");
        assert_eq!(made["end"], "2027-03-10T20:00:00+01:00");
        assert_eq!(made["alerts"], json!(["30m", "email:1d"]));
        let shown = s.says(&["show", id(&made)]).await;
        for part in [
            "Wed 10 March 2027, 18:00 to 20:00  Choir",
            "Where: Storgata 1",
            "Alerts: 30 minutes before; 1 day before, by email",
            "| Bring the notes",
        ] {
            assert!(shown.contains(part), "no {part} in {shown}");
        }

        // What isn't given stays.
        let changed = s
            .json(&[
                "change",
                id(&made),
                "--title",
                "Choir practice",
                "--start",
                "2027-03-11 19:00",
            ])
            .await;
        assert_eq!(changed["title"], "Choir practice");
        assert_eq!(changed["end"], "2027-03-11T21:00:00+01:00");
        assert_eq!(changed["where"], "Storgata 1");
        let agenda = ["agenda", "2027-03-11", "--days", "1", "--account"];
        let agenda = [&agenda[..], &[&s.account.email]].concat();
        let answer = s.json(&agenda).await;
        assert!(listed(&answer).contains(&("Choir practice", "2027-03-11T19:00:00+01:00")));
        assert!(s.says(&agenda).await.contains("Choir practice"));

        let day = s
            .json(&[
                "new",
                "--calendar",
                &s.id(),
                "--title",
                "Trip",
                "--start",
                "2027-03-20",
                "--end",
                "2027-03-22",
            ])
            .await;
        assert_eq!(day["last_day"], "2027-03-22");

        // Nothing is deleted without a yes.
        let asked = s.refuses(&["rm", id(&changed)]).await;
        assert!(asked.ends_with("Nothing was deleted.\n"), "{asked}");
        assert_eq!(s.march().await.len(), 2);
        assert_eq!(s.says(&["rm", id(&changed), "--yes"]).await, "Deleted\n");
        assert_eq!(s.march().await, these(&[("Trip", "03-20 00:00")]));
        let gone = s.refuses(&["show", id(&changed)]).await;
        assert!(gone.contains("not there any more"), "{gone}");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_works_with_repeats() {
    live(async |s| {
        let made = s
            .json(&[
                "new",
                "--calendar",
                s.name(),
                "--title",
                "Run",
                "--start",
                "2027-03-01 07:00",
                "--repeat",
                "week",
                "--on",
                "mon,thu",
                "--times",
                "6",
            ])
            .await;
        assert_eq!(
            made["repeats"],
            "Every week on Monday and Thursday, 6 times"
        );
        let answer = s.json(&["agenda", "2027-03-01", "--days", "31"]).await;
        let runs: Vec<&Value> = answer["events"]
            .as_array()
            .expect("events")
            .iter()
            .filter(|one| one["title"] == "Run")
            .collect();
        assert_eq!(runs.len(), 6);
        // It must be said which ones are meant.
        let asked = s.refuses(&["change", id(runs[1]), "--title", "Swim"]).await;
        assert!(asked.contains("repeats"), "{asked}");
        s.says(&["change", id(runs[1]), "--title", "Swim", "--scope", "this"])
            .await;
        s.says(&["rm", id(runs[2]), "--scope", "this", "--yes"])
            .await;
        s.says(&["rm", id(runs[4]), "--scope", "later", "--yes"])
            .await;
        let left = [
            ("Run", "03-01 07:00"),
            ("Swim", "03-04 07:00"),
            ("Run", "03-11 07:00"),
        ];
        assert_eq!(s.march().await, these(&left));
        s.says(&["rm", id(runs[0]), "--scope", "all", "--yes"])
            .await;
        assert_eq!(s.march().await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_copies_moves_and_files() {
    live(async |s| {
        let made = s
            .json(&[
                "new",
                "--calendar",
                s.name(),
                "--title",
                "Dinner",
                "--start",
                "2027-03-05 19:00",
            ])
            .await;
        s.with_another(async |other| {
            assert_eq!(s.says(&["cp", id(&made), &other.name]).await, "Copied\n");
            assert_eq!(s.march().await.len(), 1);
            let there = async || s.between(&other.id, "2027-03-01", "2027-03-31").await;
            assert_eq!(there().await, these(&[("Dinner", "03-05 19:00")]));
            assert_eq!(s.says(&["mv", id(&made), &other.name]).await, "Moved\n");
            assert_eq!(s.march().await, []);
            assert_eq!(there().await.len(), 2);

            let saved = s.json(&["export", &other.name, "--to", "."]).await;
            let file = saved["saved_as"].as_str().expect("a file");
            let text = std::fs::read_to_string(s.local.path().join(file)).expect("is there");
            assert_eq!(text.matches("SUMMARY:Dinner").count(), 2);
            let said = s.says(&["import", file, "--calendar", s.name()]).await;
            assert_eq!(said, "Imported 2 events.\n");
            assert_eq!(s.march().await.len(), 2);
            let file = s.write("wrong.ics", "no calendar");
            let file = file.to_str().expect("text");
            s.refuses(&["import", file, "--calendar", s.name()]).await;
        })
        .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_manages_calendars() {
    live(async |s| {
        let word = new_word();
        let first = format!("Connectivity test {word}");
        s.sweeping(&word, async || {
            let made = s
                .json(&["new-calendar", &first, "--about", "By a test", "--color", "Fern"])
                .await;
            let made = made["id"].as_str().expect("an id");
            let here = async || {
                let answer = s.json(&["calendars"]).await;
                let all = answer["calendars"].as_array().expect("calendars").clone();
                all.into_iter().find(|one| one["id"] == made)
            };
            let before = here().await.expect("is there");
            assert_eq!(before["about"], "By a test");
            let second = format!("{first} b");
            s.says(&["change-calendar", &first, "--name", &second, "--color", "Reef", "--shown", "false"])
                .await;
            let after = here().await.expect("is there");
            assert_eq!((&after["name"], &after["shown"]), (&json!(second), &json!(false)));
            assert_ne!(after["color"], before["color"]);
            assert!(s.says(&["calendars"]).await.contains("(hidden)"));

            let said = s
                .says(&["usual", &second, "--minutes", "45", "--alert", "1h", "--whole-day-alert", "none"])
                .await;
            assert_eq!(
                said,
                "New events are 45 minutes long\nAlerts: 1 hour before\nAlerts of whole days: None\n"
            );
            assert_eq!(s.json(&["usual", &second]).await["minutes"], 45);

            let asked = s.refuses(&["rm-calendar", &second]).await;
            assert!(asked.ends_with("Nothing was deleted.\n"), "{asked}");
            s.says(&["rm-calendar", &second, "--yes"]).await;
            assert!(here().await.is_none());
        })
        .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_looks_around() {
    live(async |s| {
        assert!(s.says(&["accounts"]).await.contains(&s.account.email));
        assert_eq!(s.json(&["accounts"]).await[0]["id"], json!(s.account.id));
        let word = new_word();
        s.says(&[
            "new",
            "--calendar",
            s.name(),
            "--title",
            &word,
            "--start",
            "2027-03-08",
            "--note",
            "blue",
        ])
        .await;
        let found = s.json(&["search", &word, "blue"]).await;
        assert_eq!(listed(&found), [(word.as_str(), "2027-03-08")]);
        assert_eq!(listed(&s.json(&["search", &word, "red"]).await), []);
        assert!(s.json(&["invitations"]).await["events"].is_array());
        let holidays = s.json(&["holidays"]).await;
        assert!(holidays.as_array().expect("a list").len() > 20);

        // The account's own choice comes back.
        let default = async || {
            let all = s.service.calendars().await.expect("lists");
            all.into_iter().find(|one| one.is_default)
        };
        let before = default().await.expect("there is one");
        s.says(&["default", s.name()]).await;
        let now = default().await;
        let back = s.service.set_default(&before.id).await;
        back.expect("the default is as it was");
        assert_eq!(now.expect("there is one").id, s.calendar.id);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_says_what_is_wrong() {
    live(async |s| {
        let new = ["new", "--calendar", s.name(), "--title", "x"];
        let new = |more: &[&'static str]| [&new[..], more].concat();
        for (words, said) in [
            (new(&[]), "start"),
            (new(&["--start", "tomorrow"]), "tomorrow"),
            (
                new(&["--start", "2027-03-10 18:00", "--end", "17:00"]),
                "The event ends before it starts.",
            ),
            (new(&["--start", "2027-03-10", "--alert", "soon"]), "soon"),
            (
                new(&["--start", "2027-03-10 18:00", "--zone", "Mars"]),
                "Mars",
            ),
            (new(&["--start", "2027-03-10", "--color", "Mud"]), "Mud"),
            (
                vec!["change-calendar", "no such one", "--name", "x"],
                "no such one",
            ),
            (vec!["add-holidays", "Atlantis"], "Atlantis"),
        ] {
            let error = s.refuses(&words).await;
            assert!(error.contains(said), "{words:?}: {error}");
        }
        assert_eq!(s.march().await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_adds_holidays_and_links() {
    live(async |s| {
        let (added, days) = s
            .holidays(async |country, _| {
                s.says(&["add-holidays", country, "--color", "Fern"]).await;
            })
            .await;
        assert!(!added.writable);
        assert!(!days.is_empty(), "there are days in it");

        let word = new_word();
        let name = format!("Connectivity test {word}");
        s.sweeping(&word, async || {
            let id = s.says(&["follow", LINK, &name]).await;
            let all = s.json(&["calendars"]).await;
            let all = all["calendars"].as_array().expect("calendars");
            let one = all.iter().find(|one| one["id"] == id.trim());
            let one = one.expect("is there");
            assert_eq!(
                (&one["kind"], &one["writable"]),
                (&json!("followed"), &json!(false))
            );
        })
        .await;
    })
    .await;
}
