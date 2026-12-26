//! What needs room for one more calendar, or deletes one, against the real
//! Proton, on the test account (`docs/testing.md`). It is one test, because
//! Proton lets an app delete calendars only for about a minute after the
//! password. It starts with deleting every calendar that tests left, and so
//! none is there after it.

use accounts_client::App;
use calendar_data::Tz;
use chrono::NaiveDate;
use proton_calendar::{Calendars, Kind};
use proton_testkit::{TestAccount, is_test_calendar, new_test_calendar};

/// A calendar for everyone, from its maker.
const LINK: &str = "https://calendar.google.com/calendar/ical/\
    en.norwegian%23holiday%40group.v.calendar.google.com/public/basic.ics";

fn day(text: &str) -> NaiveDate {
    text.parse().expect("a day")
}

/// Someone who knows nothing yet, so that everything comes from Proton.
async fn reader() -> Calendars {
    let (api, keys) = TestAccount::find(App::Calendar).await.proton().await;
    Calendars::new(api, keys)
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn calendars_are_deleted_followed_and_added() {
    let calendars = reader().await;
    let made = calendars.calendars().await.expect("lists");
    for one in made.iter().filter(|one| is_test_calendar(one)) {
        let deleted = calendars.delete_calendar(&one.id).await;
        deleted.expect("deletes what the tests left");
    }

    let made = calendars.create_calendar(&new_test_calendar()).await;
    let made = made.expect("makes one");
    calendars.delete_calendar(&made).await.expect("deletes it");

    let mut new = new_test_calendar();
    new.link = Some(LINK.to_owned());
    let followed = calendars.create_calendar(&new).await.expect("follows");
    let list = reader().await.calendars().await;
    calendars.delete_calendar(&followed).await.expect("stops");
    let list = list.expect("lists");
    let found = list.iter().find(|one| one.id == followed);
    let found = found.expect("it is there");
    assert_eq!((found.kind, found.writable), (Kind::Subscribed, false));

    let known = calendars.holidays().await.expect("lists them");
    println!("ANSWER Proton has {} calendars of holidays", known.len());
    let new = known
        .iter()
        .find(|one| list.iter().all(|calendar| calendar.id != one.id));
    let new = new.expect("one the account doesn't have");
    let added = calendars.add_holidays(&new.id, "#1DA583").await;
    added.expect("adds it");
    let fresh = reader().await;
    let list = fresh.calendars().await;
    let days = fresh
        .events(
            &new.id,
            day("2027-01-01"),
            day("2027-12-31"),
            Tz::Europe__Oslo,
        )
        .await;
    let gone = calendars.delete_calendar(&new.id).await;
    gone.expect("takes it away");
    let list = list.expect("lists");
    let added = list.iter().find(|one| one.id == new.id);
    let added = added.expect("it is in the list");
    assert_eq!((added.kind, added.writable), (Kind::Holidays, false));
    let days = days.expect("reads them");
    assert!(!days.is_empty(), "a year has holidays");
    for one in &days {
        assert_eq!((&one.unreadable, &one.doubt), (&None, &None));
        assert!(one.event.all_day() && !one.event.title.is_empty());
    }

    let left = reader().await.calendars().await.expect("lists");
    let ours = |one: &&_| is_test_calendar(one);
    assert_eq!(left.iter().filter(ours).count(), 0);
    let gone = |id: &proton_calendar::CalendarId| left.iter().all(|one| one.id != *id);
    assert!(gone(&made) && gone(&followed) && gone(&new.id));
}
