//! Calendars against the real Proton, on the test account
//! (`docs/testing.md`). Each test works in a calendar that belongs to the
//! tests, and starts with it empty. What was written is read back by a second reader that
//! knows nothing yet, so that it comes from Proton.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use accounts_client::App;
use calendar_data::{Alert, By, Ends, Event, Moment, Property, Repeat, Scope, Tz};
use chrono::{Duration, NaiveDate, NaiveDateTime};
use proton_calendar::{
    CalendarDetails, CalendarError, CalendarEventId, CalendarId, Calendars, Defaults,
    DefaultsChange, Found, Kind,
};
use proton_testkit::{TestAccount, in_test_calendar, with_second_calendar};

const ZONE: Tz = Tz::Europe__Oslo;

fn time(text: &str) -> Moment {
    let clock = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time");
    Moment::Time(clock, ZONE)
}

fn day(text: &str) -> NaiveDate {
    text.parse().expect("a day")
}

/// From 18:00 to 20:00 on Thursday 10 January 2030.
fn dinner() -> Event {
    let (start, end) = (time("2030-01-10 18:00"), time("2030-01-10 20:00"));
    Event {
        title: "Dinner".to_owned(),
        ..Event::new(String::new(), start, end)
    }
}

fn weekly(ends: Ends) -> Event {
    let mut event = dinner();
    let mut repeat: Repeat = "FREQ=WEEKLY".parse().expect("a rule");
    repeat.ends = ends;
    event.repeat = Some(repeat);
    event
}

async fn reader() -> Calendars {
    let (api, keys) = TestAccount::find(App::Calendar).await.proton().await;
    Calendars::new(api, keys)
}

/// What is in the calendar from January to March 2030, in order, as Proton
/// tells someone who asks for the first time.
async fn stored(id: &CalendarId) -> Vec<Found> {
    let found = reader()
        .await
        .events(id, day("2030-01-01"), day("2030-03-31"), ZONE)
        .await;
    let mut found = found.expect("reads the events");
    found.sort_by_key(|one| one.event.start.instant(ZONE));
    for one in &found {
        assert_eq!((&one.unreadable, &one.doubt), (&None, &None));
    }
    found
}

fn starts(found: &[Found]) -> Vec<String> {
    let shown = found
        .iter()
        .map(|one| one.event.start.clock().format("%m-%d %H:%M"));
    shown.map(|start| start.to_string()).collect()
}

/// The event as the user has it before them, opened at one of its repeats.
async fn opened(calendars: &Calendars, id: &CalendarId, start: &str) -> Found {
    let on = time(start).clock().date();
    let found = calendars.events(id, on, on, ZONE).await.expect("reads");
    let mut there = found
        .into_iter()
        .filter(|one| one.event.start.clock() == time(start).clock());
    there.next().expect("the repeat is there")
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn events_come_back_as_they_were_made() {
    in_test_calendar(async |calendars, id| {
        let mut full = dinner();
        full.title = "Middag 🍲 æøå, \"sent\"; ja\\nei".to_owned();
        full.place = "Storgata 1, Oslo".to_owned();
        full.note = "One\nTwo\n\n  <b>three</b> ".to_owned();
        full.alerts = Some(vec![
            Alert::notification(15),
            Alert {
                by: By::Email,
                before: 1440,
            },
            Alert::notification(90),
        ]);
        full.other = vec![
            Property::new("TRANSP", "TRANSPARENT"),
            Property::text("X-CONNECTIVITY-TEST", "kept"),
        ];
        let mut silent = dinner();
        silent.alerts = Some(Vec::new());
        let mut abroad = dinner();
        let there = |text| Moment::Time(time(text).clock(), Tz::America__New_York);
        abroad.start = there("2030-01-11 22:00");
        abroad.end = there("2030-01-12 01:30");
        let mut universal = dinner();
        universal.start = Moment::Time(time("2030-01-13 08:00").clock(), Tz::UTC);
        universal.end = universal.start;
        let mut whole = dinner();
        whole.start = Moment::Day(day("2030-01-14"));
        whole.end = Moment::Day(day("2030-01-15"));
        whole.alerts = Some(vec![Alert::notification(900), Alert::notification(-540)]);
        let mut long = dinner();
        long.start = Moment::Day(day("2030-01-20"));
        long.end = Moment::Day(day("2030-02-03"));

        let mut different = Vec::new();
        for made in [full, silent, abroad, universal, whole, long] {
            let made_id = calendars.create(id, made.clone()).await;
            let made_id = made_id.unwrap_or_else(|error| panic!("{}: {error}", made.title));
            let read = reader().await.event(id, &made_id).await.expect("reads it");
            assert_eq!((&read.unreadable, &read.doubt), (&None, &None));
            let mut expected = made;
            // They come back with the nearest first.
            if let Some(alerts) = &mut expected.alerts {
                alerts.sort_by_key(|alert| alert.before);
            }
            expected.uid.clone_from(&read.event.uid);
            expected.stamp = read.event.stamp;
            assert!(read.event.uid.ends_with("@proton.me"));
            let mut event = read.event;
            for one in [&mut event, &mut expected] {
                one.other.sort_by(|a, b| a.name.cmp(&b.name));
            }
            if event != expected {
                different.push((event, expected));
            }
        }
        // All at once, so that one run finds them all.
        assert!(different.is_empty(), "read, made: {different:#?}");
        let found = stored(id).await;
        assert_eq!(found.len(), 6);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_event_can_be_changed_and_deleted() {
    in_test_calendar(async |calendars, id| {
        let made = calendars.create(id, dinner()).await.expect("makes");
        let mut changed = dinner();
        changed.title = "Lunch".to_owned();
        changed.start = Moment::Day(day("2030-01-12"));
        changed.end = Moment::Day(day("2030-01-14"));
        changed.note = "Moved".to_owned();
        let same = calendars
            .change(id, &made, dinner().start, changed, Scope::All)
            .await;
        assert_eq!(same.expect("changes"), made);
        let found = stored(id).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].event.title, "Lunch");
        assert_eq!(found[0].event.start, Moment::Day(day("2030-01-12")));
        assert_eq!(found[0].event.length(), Duration::days(2));

        calendars
            .delete(id, &made, found[0].event.start, Scope::All)
            .await
            .expect("deletes");
        assert!(stored(id).await.is_empty());
        let gone = reader().await.event(id, &made).await;
        assert!(matches!(gone, Err(CalendarError::NoEvent)), "{gone:?}");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_change_from_elsewhere_is_noticed_and_never_lost() {
    in_test_calendar(async |calendars, id| {
        let made = calendars.create(id, dinner()).await.expect("makes");
        let (first, last) = (day("2030-01-01"), day("2030-01-31"));
        let seen = calendars.events(id, first, last, ZONE).await;
        assert_eq!(seen.expect("reads").len(), 1);

        // Proton counts in whole seconds.
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let elsewhere = reader().await;
        elsewhere.event(id, &made).await.expect("reads");
        let mut changed = dinner();
        changed.title = "Changed elsewhere".to_owned();
        elsewhere
            .change(id, &made, changed.start, changed, Scope::All)
            .await
            .expect("changes");
        elsewhere.create(id, dinner()).await.expect("makes");

        let mut late = dinner();
        late.title = "Too late".to_owned();
        let refused = calendars
            .change(id, &made, late.start, late, Scope::All)
            .await;
        assert!(
            matches!(refused, Err(CalendarError::Changed)),
            "{refused:?}"
        );
        assert!(calendars.refresh().await.expect("asks for changes"));
        let seen = calendars.events(id, first, last, ZONE).await;
        let mut titles: Vec<String> = seen
            .expect("reads")
            .into_iter()
            .map(|one| one.event.title)
            .collect();
        titles.sort();
        assert_eq!(titles, ["Changed elsewhere", "Dinner"]);

        elsewhere
            .delete(id, &made, dinner().start, Scope::All)
            .await
            .expect("deletes");
        assert!(calendars.refresh().await.expect("asks for changes"));
        let seen = calendars.events(id, first, last, ZONE).await;
        assert_eq!(seen.expect("reads").len(), 1);
        assert!(!calendars.refresh().await.expect("asks for changes"));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn every_kind_of_repeat_is_taken() {
    let until = Ends::on(day("2030-02-20"), dinner().start);
    let rules: Vec<(String, Ends)> = [
        "FREQ=DAILY",
        "FREQ=DAILY;INTERVAL=3",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH",
        "FREQ=MONTHLY",
        "FREQ=MONTHLY;BYDAY=2TH",
        "FREQ=MONTHLY;BYDAY=-1TH",
        "FREQ=YEARLY",
    ]
    .into_iter()
    .flat_map(|rule| [Ends::Never, Ends::After(5), until].map(|ends| (rule.to_owned(), ends)))
    .collect();
    in_test_calendar(async |calendars, id| {
        let mut refused = Vec::new();
        for (rule, ends) in rules {
            let mut event = dinner();
            if rule.contains("-1TH") {
                event.start = time("2030-01-31 18:00");
                event.end = time("2030-01-31 20:00");
            }
            let mut repeat: Repeat = rule.parse().expect("a rule");
            repeat.ends = ends;
            event.repeat = Some(repeat);
            match calendars.create(id, event.clone()).await {
                Ok(made) => {
                    let read = reader().await.event(id, &made).await.expect("reads");
                    let read = read.event.repeat.expect("it repeats");
                    // Proton keeps the end as the same moment in UTC.
                    let ends = match (read.ends, ends) {
                        (Ends::Until(one), Ends::Until(other)) => {
                            assert_eq!(one.instant(ZONE), other.instant(ZONE));
                            ends
                        }
                        (read, _) => read,
                    };
                    assert_eq!(Some(Repeat { ends, ..read }), event.repeat);
                }
                Err(error) => refused.push(format!("{rule} {ends:?}: {error}")),
            }
        }
        assert!(refused.is_empty(), "{refused:#?}");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn one_repeat_can_change_and_go() {
    in_test_calendar(async |calendars, id| {
        let made = calendars.create(id, weekly(Ends::After(4))).await;
        let made = made.expect("makes");
        let second = opened(calendars, id, "2030-01-17 18:00").await;
        let mut changed = second.event.clone();
        changed.title = "Earlier".to_owned();
        changed.start = time("2030-01-17 12:00");
        changed.end = time("2030-01-17 13:00");
        let single = calendars
            .change(id, &made, second.event.start, changed, Scope::This)
            .await
            .expect("changes one");
        assert_ne!(single, made);
        let expected = ["01-10 18:00", "01-17 12:00", "01-24 18:00", "01-31 18:00"];
        assert_eq!(starts(&stored(id).await), expected);

        // The changed one can change again, and stays one.
        let again = opened(calendars, id, "2030-01-17 12:00").await;
        let mut changed = again.event.clone();
        changed.title = "Earlier still".to_owned();
        let same = calendars
            .change(id, &single, again.event.start, changed, Scope::This)
            .await;
        assert_eq!(same.expect("changes it again"), single);
        assert_eq!(stored(id).await[1].event.title, "Earlier still");

        calendars
            .delete(id, &single, again.event.start, Scope::This)
            .await
            .expect("deletes the changed one");
        let expected = ["01-10 18:00", "01-24 18:00", "01-31 18:00"];
        assert_eq!(starts(&stored(id).await), expected);
        calendars
            .delete(id, &made, time("2030-01-31 18:00"), Scope::This)
            .await
            .expect("deletes one");
        assert_eq!(starts(&stored(id).await), ["01-10 18:00", "01-24 18:00"]);
        for start in ["2030-01-10 18:00", "2030-01-24 18:00"] {
            calendars
                .delete(id, &made, time(start), Scope::This)
                .await
                .expect("deletes one");
        }
        // With the last one, the event itself is gone.
        let gone = reader().await.event(id, &made).await;
        assert!(matches!(gone, Err(CalendarError::NoEvent)), "{gone:?}");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn later_repeats_can_change_and_go() {
    in_test_calendar(async |calendars, id| {
        let made = calendars.create(id, weekly(Ends::After(5))).await;
        let made = made.expect("makes");
        // One of the later ones was changed alone. It goes with them.
        let fourth = opened(calendars, id, "2030-01-31 18:00").await;
        let mut alone = fourth.event.clone();
        alone.title = "Alone".to_owned();
        calendars
            .change(id, &made, fourth.event.start, alone, Scope::This)
            .await
            .expect("changes one");
        let third = opened(calendars, id, "2030-01-24 18:00").await;
        let mut changed = third.event.clone();
        changed.title = "Late dinner".to_owned();
        changed.start = time("2030-01-25 20:00");
        changed.end = time("2030-01-25 21:00");
        let later = calendars
            .change(id, &made, third.event.start, changed, Scope::Later)
            .await
            .expect("changes the later ones");
        assert_ne!(later, made);
        let found = stored(id).await;
        assert_eq!(
            starts(&found),
            [
                "01-10 18:00",
                "01-17 18:00",
                "01-25 20:00",
                "02-01 20:00",
                "02-08 20:00"
            ]
        );
        assert_eq!(found[1].event.title, "Dinner");
        assert_eq!(found[3].event.title, "Late dinner");

        calendars
            .delete(id, &later, time("2030-02-01 20:00"), Scope::Later)
            .await
            .expect("deletes the later ones");
        assert_eq!(
            starts(&stored(id).await),
            ["01-10 18:00", "01-17 18:00", "01-25 20:00"]
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn all_repeats_can_change_and_go() {
    in_test_calendar(async |calendars, id| {
        let ends = Ends::on(day("2030-01-31"), dinner().start);
        let made = calendars.create(id, weekly(ends)).await.expect("makes");
        let second = opened(calendars, id, "2030-01-17 18:00").await;
        let mut alone = second.event.clone();
        alone.title = "Alone".to_owned();
        calendars
            .change(id, &made, second.event.start, alone, Scope::This)
            .await
            .expect("changes one");

        // A new title leaves the one that was changed alone as it is.
        let third = opened(calendars, id, "2030-01-24 18:00").await;
        let mut renamed = third.event.clone();
        renamed.title = "Supper".to_owned();
        calendars
            .change(id, &made, third.event.start, renamed, Scope::All)
            .await
            .expect("renames all");
        let titles = |found: Vec<Found>| -> Vec<String> {
            found.into_iter().map(|one| one.event.title).collect()
        };
        assert_eq!(
            titles(stored(id).await),
            ["Supper", "Alone", "Supper", "Supper"]
        );

        // Other times don't.
        let third = opened(calendars, id, "2030-01-24 18:00").await;
        let mut moved = third.event.clone();
        moved.start = time("2030-01-24 19:00");
        calendars
            .change(id, &made, third.event.start, moved, Scope::All)
            .await
            .expect("moves all");
        let found = stored(id).await;
        assert_eq!(
            starts(&found),
            ["01-10 19:00", "01-17 19:00", "01-24 19:00", "01-31 19:00"]
        );
        assert_eq!(titles(found), ["Supper"; 4]);

        // It can stop repeating.
        let first = opened(calendars, id, "2030-01-10 19:00").await;
        let mut once = first.event.clone();
        once.repeat = None;
        calendars
            .change(id, &made, first.event.start, once, Scope::All)
            .await
            .expect("stops repeating");
        assert_eq!(starts(&stored(id).await), ["01-10 19:00"]);
        calendars
            .delete(id, &made, first.event.start, Scope::All)
            .await
            .expect("deletes");
        assert!(stored(id).await.is_empty());
    })
    .await;
}

/// Someone else who has the calendar open must see all of it go, at once.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_repeat_changed_alone_goes_with_all_others() {
    in_test_calendar(async |calendars, id| {
        let made = calendars.create(id, weekly(Ends::After(6))).await;
        let made = made.expect("makes");
        let (first, last) = (day("2030-01-01"), day("2030-03-31"));
        let follower = reader().await;
        let seen = async || {
            follower.refresh().await.expect("asks for changes");
            let found = follower.events(id, first, last, ZONE).await;
            let mut found: Vec<(String, String)> = found
                .expect("reads")
                .iter()
                .map(|one| {
                    (
                        starts(std::slice::from_ref(one)).remove(0),
                        one.event.title.clone(),
                    )
                })
                .collect();
            found.sort();
            found
        };
        assert_eq!(seen().await.len(), 6);
        let second = opened(calendars, id, "2030-01-17 18:00").await;
        let mut alone = second.event.clone();
        alone.title = "Alone".to_owned();
        let changed = calendars.change(id, &made, second.event.start, alone, Scope::This);
        changed.await.expect("changes one");
        assert_eq!(seen().await.len(), 6);
        let fourth = opened(calendars, id, "2030-01-31 18:00").await;
        let gone = calendars.delete(id, &made, fourth.event.start, Scope::Later);
        gone.await.expect("deletes the later ones");
        assert_eq!(seen().await.len(), 3);

        let gone = calendars
            .delete(id, &made, dinner().start, Scope::All)
            .await;
        let at_once = seen().await;
        let there = starts(&stored(id).await);
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let later = seen().await;
        let there_later = starts(&stored(id).await);
        assert!(
            gone.is_ok()
                && at_once.is_empty()
                && there.is_empty()
                && later.is_empty()
                && there_later.is_empty(),
            "deleted: {gone:?}. The follower saw {at_once:?}, then {later:?}. \
             Proton had {there:?}, then {there_later:?}"
        );
    })
    .await;
}

/// Not a promise of Proton's, but what the app shows depends on it: whether
/// asking for a month tells of a repeat that was moved out of it.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_repeat_moved_far_away_leaves_its_old_place() {
    in_test_calendar(async |calendars, id| {
        let made = calendars.create(id, weekly(Ends::After(3))).await;
        let made = made.expect("makes");
        let second = opened(calendars, id, "2030-01-17 18:00").await;
        let mut far = second.event.clone();
        far.start = time("2030-09-17 18:00");
        far.end = time("2030-09-17 20:00");
        calendars
            .change(id, &made, second.event.start, far, Scope::This)
            .await
            .expect("changes one");
        let shown = starts(&stored(id).await);
        let told = !shown.contains(&"01-17 18:00".to_owned());
        println!("ANSWER a month tells of a repeat moved out of it: {told}");
        // Reading everything always gets it right.
        let whole = reader().await;
        assert_eq!(whole.everything(id).await.expect("reads all").len(), 2);
        let january = whole
            .events(id, day("2030-01-01"), day("2030-01-31"), ZONE)
            .await;
        let mut january = january.expect("reads");
        january.sort_by_key(|one| one.event.start.instant(ZONE));
        assert_eq!(starts(&january), ["01-10 18:00", "01-24 18:00"]);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn events_move_to_another_calendar() {
    in_test_calendar(async |calendars, from| {
        let account = TestAccount::find(App::Calendar).await;
        with_second_calendar(&account, from, async |to| {
            calendars.refresh().await.expect("sees the second calendar");
            let once = calendars.create(from, dinner()).await.expect("makes");
            let series = calendars.create(from, weekly(Ends::After(3))).await;
            let series = series.expect("makes");
            let second = opened(calendars, from, "2030-01-17 18:00").await;
            let mut alone = second.event.clone();
            alone.title = "Alone".to_owned();
            calendars
                .change(from, &series, second.event.start, alone, Scope::This)
                .await
                .expect("changes");
            for event in [once, series] {
                let moved = calendars.move_to(from, &event, to).await;
                let moved = moved.expect("moves");
                reader().await.event(to, &moved).await.expect("is there");
            }
            assert!(stored(from).await.is_empty());
            let arrived = stored(to).await;
            let titles: Vec<&str> = arrived.iter().map(|one| one.event.title.as_str()).collect();
            assert_eq!(titles, ["Dinner", "Dinner", "Alone", "Dinner"]);
        })
        .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_file_goes_in_and_comes_out() {
    let events: Vec<String> = (0..23)
        .map(|number| {
            format!(
                "BEGIN:VEVENT\r\nUID:connectivity-test-{number}@example.com\r\n\
                 DTSTAMP:20300101T000000Z\r\nDTSTART;TZID=Europe/Oslo:20300110T{number:02}0000\r\n\
                 DTEND;TZID=Europe/Oslo:20300110T{number:02}3000\r\nSUMMARY:Number {number}\r\n\
                 END:VEVENT\r\n"
            )
        })
        .collect();
    let events = events.concat();
    let file = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n\
         BEGIN:VEVENT\r\nUID:connectivity-test-series@example.com\r\nDTSTAMP:20300101T000000Z\r\n\
         RECURRENCE-ID:20300213T090000Z\r\nDTSTART:20300213T100000Z\r\nDTEND:20300213T110000Z\r\n\
         SUMMARY:Later\r\nEND:VEVENT\r\n\
         BEGIN:VEVENT\r\nUID:connectivity-test-series@example.com\r\nDTSTAMP:20300101T000000Z\r\n\
         DTSTART:20300206T090000Z\r\nDTEND:20300206T100000Z\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n\
         SUMMARY:Series\r\nATTENDEE:mailto:nobody@example.com\r\nEND:VEVENT\r\n\
         {events}\
         BEGIN:VEVENT\r\nUID:broken\r\nSUMMARY:Broken\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    in_test_calendar(async |calendars, id| {
        let result = calendars.import(id, &file, ZONE).await.expect("imports");
        assert_eq!((result.added, result.without_people), (25, 1), "{result:?}");
        assert_eq!(result.left_out.len(), 1);
        assert_eq!(result.left_out[0].0, "Broken");
        let found = stored(id).await;
        assert_eq!(found.len(), 26);

        // The same file again changes the events, and adds none.
        let changed = file.replace("Number 7", "Number seven");
        let result = calendars.import(id, &changed, ZONE).await.expect("imports");
        assert_eq!(result.added, 25, "{result:?}");
        let found = stored(id).await;
        assert_eq!(found.len(), 26);
        assert_eq!(found[7].event.title, "Number seven");

        let (text, unread) = reader().await.export(id, ZONE).await.expect("exports");
        assert_eq!(unread, 0);
        let again = calendar_data::read_file(&text, ZONE).expect("reads the file");
        assert_eq!(again.events.len(), 25);
        assert!(again.skipped.is_empty());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_calendar_can_be_changed() {
    in_test_calendar(async |calendars, id| {
        let find = async || {
            let list = reader().await.calendars().await.expect("lists");
            let found = list.into_iter().find(|one| one.id == *id);
            found.expect("the calendar is there")
        };
        let made = find().await;
        assert_eq!((made.kind, made.shown), (Kind::Own, true));
        assert!(made.writable && made.active && made.owner.is_none());
        let details = CalendarDetails {
            name: Some("Connectivity test, renamed æøå".to_owned()),
            about: Some("Other words".to_owned()),
            color: Some("#EC3E7C".to_owned()),
            shown: Some(false),
        };
        calendars
            .change_calendar(id, &details)
            .await
            .expect("changes");
        let changed = find().await;
        assert_eq!(Some(changed.name), details.name);
        assert_eq!(Some(changed.about), details.about);
        assert_eq!(Some(changed.color), details.color);
        assert!(!changed.shown);

        let usual = calendars.defaults(id).await.expect("reads");
        let all = |defaults: &Defaults| DefaultsChange {
            minutes: Some(defaults.minutes),
            alerts: Some(defaults.alerts.clone()),
            day_alerts: Some(defaults.day_alerts.clone()),
        };
        assert!(usual.minutes > 0);
        let defaults = Defaults {
            minutes: 90,
            alerts: vec![Alert::notification(30), Alert::notification(90)],
            day_alerts: vec![Alert::notification(900)],
        };
        calendars
            .set_defaults(id, &all(&defaults))
            .await
            .expect("changes");
        let read = reader().await.defaults(id).await;
        // One alone leaves the others as they are, also if another program
        // changes it.
        let shorter = DefaultsChange {
            minutes: Some(45),
            ..DefaultsChange::default()
        };
        let alone = reader().await.set_defaults(id, &shorter).await;
        let after = calendars.defaults(id).await;
        // As they were, for the next test.
        calendars
            .set_defaults(id, &all(&usual))
            .await
            .expect("changes back");
        assert_eq!(read.expect("reads"), defaults);
        alone.expect("changes one");
        let expected = Defaults {
            minutes: 45,
            ..defaults
        };
        assert_eq!(after.expect("reads"), expected);
        // An event without alerts of its own keeps saying so.
        let made = calendars.create(id, dinner()).await.expect("makes");
        let read = reader().await.event(id, &made).await.expect("reads");
        assert_eq!(read.event.alerts, None);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn new_events_can_go_to_another_calendar() {
    in_test_calendar(async |calendars, id| {
        let before = calendars.default_calendar().await.expect("reads");
        calendars.set_default(id).await.expect("changes");
        let during = reader().await.default_calendar().await;
        // As it was, whatever the test found.
        if let Some(before) = &before {
            calendars.set_default(before).await.expect("changes back");
        }
        assert_eq!(during.expect("reads").as_ref(), Some(id));
        let after = reader().await.default_calendar().await.expect("reads");
        assert_eq!(after, before);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn long_stretches_show_everything_once() {
    in_test_calendar(async |calendars, id| {
        let mut yearly = dinner();
        yearly.title = "Yearly".to_owned();
        yearly.repeat = Some("FREQ=YEARLY".parse().expect("a rule"));
        let mut late = dinner();
        late.title = "Late".to_owned();
        late.start = time("2031-02-10 18:00");
        late.end = time("2031-02-10 20:00");
        for event in [yearly, late] {
            calendars.create(id, event).await.expect("makes");
        }
        // In parts of 93 days, and so long that every event is read instead.
        for (first, last, expected) in [
            ("2030-06-01", "2031-03-31", 2),
            ("2030-01-01", "2033-12-31", 5),
        ] {
            let found = reader().await.events(id, day(first), day(last), ZONE).await;
            let found = found.unwrap_or_else(|error| panic!("{first} to {last}: {error}"));
            assert_eq!(found.len(), expected, "{first} to {last}");
        }
        let whole = reader().await.everything(id).await.expect("reads all");
        assert_eq!(whole.len(), 2);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_event_keeps_a_color_of_its_own() {
    in_test_calendar(async |calendars, id| {
        let mut event = dinner();
        event.color = Some("#EC3E7C".to_owned());
        // Proton's own apps offer it only in paid plans.
        let made = calendars.create(id, event.clone()).await.expect("makes");
        let read = reader().await.event(id, &made).await.expect("reads");
        assert_eq!(read.event.color, event.color);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn what_is_not_there_is_said() {
    in_test_calendar(async |calendars, id| {
        let nothing = CalendarEventId::new("AAAAAAAAAAAAAAAA==");
        let missing = calendars.event(id, &nothing).await;
        assert!(missing.is_err(), "{missing:?}");
        let nowhere = CalendarId::new("AAAAAAAAAAAAAAAA==");
        let missing = calendars.create(&nowhere, dinner()).await;
        assert!(
            matches!(missing, Err(CalendarError::NoCalendar)),
            "{missing:?}"
        );
    })
    .await;
}
