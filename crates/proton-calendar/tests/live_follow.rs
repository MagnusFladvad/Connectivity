//! What becomes of the name of a followed calendar, against the real Proton on
//! the test account (`docs/testing.md`). It runs right after the
//! password: it deletes the tests' calendars first, to have room, and its own
//! at the end.

use std::time::{Duration, Instant};

use accounts_client::App;
use calendar_data::Tz;
use chrono::NaiveDate;
use proton_calendar::{CalendarDetails, CalendarError, CalendarId, Calendars, Kind};
use proton_testkit::{TestAccount, is_test_calendar, new_test_calendar};

/// A calendar for everyone, from its maker.
const LINK: &str = "https://calendar.google.com/calendar/ical/\
    en.norwegian%23holiday%40group.v.calendar.google.com/public/basic.ics";

async fn reader() -> Calendars {
    let (api, keys) = TestAccount::find(App::Calendar).await.proton().await;
    Calendars::new(api, keys)
}

/// What Proton says now: the name, and how many events of 2027 it has read.
async fn now(id: &CalendarId) -> Result<(String, usize), CalendarError> {
    let calendars = reader().await;
    let listed = calendars.calendars().await?;
    let one = listed.into_iter().find(|one| one.id == *id);
    let one = one.ok_or(CalendarError::NoCalendar)?;
    assert_eq!((one.kind, one.writable), (Kind::Subscribed, false));
    let day = |text: &str| text.parse::<NaiveDate>().expect("a day");
    let (first, last) = (day("2027-01-01"), day("2027-12-31"));
    let events = calendars.events(id, first, last, Tz::Europe__Oslo).await?;
    Ok((one.name, events.len()))
}

/// Looks every three seconds for a while, and prints what it sees. Gives the
/// last name.
async fn watch(id: &CalendarId, what: &str, looks: u32) -> Result<String, CalendarError> {
    let mut name = String::new();
    for look in 0..looks {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let events;
        (name, events) = now(id).await?;
        println!("ANSWER {what}, look {look}: \"{name}\", {events} events");
    }
    Ok(name)
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_followed_calendar_keeps_the_name_it_was_given() {
    let calendars = reader().await;
    let listed = calendars.calendars().await.expect("lists");
    for one in listed.iter().filter(|one| is_test_calendar(one)) {
        let deleted = calendars.delete_calendar(&one.id).await;
        deleted.expect("deletes what the tests left, to have room");
    }
    let mut new = new_test_calendar();
    new.link = Some(LINK.to_owned());
    let start = Instant::now();
    let id = calendars.create_calendar(&new).await.expect("follows");
    println!("ANSWER following took {:?}", start.elapsed());

    let first = watch(&id, "after following", 4).await;
    // Also what tells a later test that this calendar is a test's.
    let again = CalendarDetails {
        name: Some(format!("{} again", new.name)),
        ..CalendarDetails::default()
    };
    let renamed = calendars.change_calendar(&id, &again).await;
    let second = watch(&id, "after a new name", 2).await;
    match calendars.delete_calendar(&id).await {
        Ok(()) => println!("ANSWER it is deleted, without the password"),
        Err(error) => println!("ANSWER it can't be deleted now, and is left: {error:?}"),
    }
    renamed.expect("takes a new name");
    assert_eq!(second.expect("is there"), again.name.expect("has a name"));
    assert_eq!(first.expect("is there"), new.name);
}
