//! Events with other people against the real Proton, on the test account
//! (`docs/testing.md`). They send emails, so they run only when somebody
//! agreed to get them: `CONNECTIVITY_TEST_GUESTS` holds their addresses, with
//! commas between them. The first one gets about seven emails, the second
//! three.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use accounts_client::App;
use calendar_data::{Answer, Event, Moment, Person, Role, Scope, Tz};
use chrono::{Duration, NaiveDateTime, Utc};
use proton_calendar::{CalendarError, CalendarEventId, CalendarId, Calendars, Found};
use proton_testkit::{TestAccount, in_test_calendar, test_guests};

const ZONE: Tz = Tz::Europe__Oslo;

/// A time of a day soon, as nobody is told about what is over.
fn soon(days: i64, hour: u32) -> Moment {
    let day = Utc::now().date_naive() + Duration::days(days);
    let time: NaiveDateTime = day.and_hms_opt(hour, 0, 0).expect("a time");
    Moment::Time(time, ZONE)
}

fn party(guests: &[String]) -> Event {
    Event {
        title: "Connectivity test party".to_owned(),
        note: "A test. It needs no answer, and is cancelled in a moment.".to_owned(),
        people: guests.iter().map(Person::new).collect(),
        ..Event::new(String::new(), soon(7, 18), soon(7, 20))
    }
}

/// The event as someone reads it who knows nothing yet.
async fn stored(id: &CalendarId, event: &CalendarEventId) -> Found {
    let (api, keys) = TestAccount::find(App::Calendar).await.proton().await;
    let found = Calendars::new(api, keys).event(id, event).await;
    let found = found.expect("reads it");
    assert_eq!((&found.unreadable, &found.doubt), (&None, &None));
    found
}

/// Checks who is in it, without printing an address.
fn has(found: &Found, guests: &[String]) {
    let same = found.event.people.len() == guests.len()
        && guests
            .iter()
            .all(|guest| found.event.people.iter().any(|one| one.is(guest)));
    assert!(same, "other people than expected are in it");
    assert!(found.event.people.iter().all(|one| one.token.is_some()));
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, and sends emails"]
async fn people_are_invited_told_and_let_go() {
    let guests = test_guests();
    in_test_calendar(async |calendars, id| {
        let event = calendars.create(id, party(&guests)).await.expect("invites");
        let made = stored(id, &event).await;
        has(&made, &guests);
        assert_eq!(made.role, Role::Host);
        assert_eq!(made.event.sequence.unwrap_or(0), 0);
        let organizer = made.event.organizer.as_ref().expect("has a host");
        assert!(calendars.addresses().contains(&organizer.email));
        let refused = calendars.answer(id, &event, Answer::Yes).await;
        assert!(matches!(refused, Err(CalendarError::NotInvited)));

        // An hour later, and without the last one if there are several.
        let mut later = made.event.clone();
        (later.start, later.end) = (soon(7, 19), soon(7, 21));
        let mut left = guests.clone();
        if left.len() > 1 {
            left.pop();
        }
        later
            .people
            .retain(|one| left.iter().any(|guest| one.is(guest)));
        let shown = made.event.start;
        let changed = calendars.change(id, &event, shown, later.clone(), Scope::All);
        assert_eq!(changed.await.expect("tells them"), event);
        let changed = stored(id, &event).await;
        has(&changed, &left);
        assert_eq!(changed.event.start, later.start);
        assert_eq!(changed.event.sequence, Some(1), "they are asked again");

        // What only the user sees, nobody is told.
        let mut own = changed.event.clone();
        own.alerts = Some(Vec::new());
        let quiet = calendars.change(id, &event, own.start, own.clone(), Scope::All);
        quiet.await.expect("changes the alerts");
        let quiet = stored(id, &event).await;
        has(&quiet, &left);
        assert_eq!(quiet.event.sequence, Some(1));

        let gone = calendars.delete(id, &event, own.start, Scope::All).await;
        gone.expect("cancels it");
        assert!(calendars.event(id, &event).await.is_err());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account, and sends emails"]
async fn people_are_told_about_one_date() {
    let guest = test_guests()[..1].to_vec();
    in_test_calendar(async |calendars, id| {
        let mut weekly = party(&guest);
        weekly.repeat = Some("FREQ=WEEKLY;COUNT=3".parse().expect("a rule"));
        let event = calendars.create(id, weekly).await.expect("invites");
        let made = stored(id, &event).await;

        // The second one is an hour later.
        let mut second = made.event.clone();
        (second.start, second.end) = (soon(14, 19), soon(14, 21));
        let shown = soon(14, 18);
        let split = calendars.change(id, &event, shown, second.clone(), Scope::Later);
        assert!(matches!(split.await, Err(CalendarError::NotOnlyLater)));
        second.repeat.clone_from(&made.event.repeat);
        let alone = calendars.change(id, &event, shown, second, Scope::This);
        let alone = alone.await.expect("tells them about one date");
        let single = stored(id, &alone).await;
        has(&single, &guest);
        assert_eq!(single.event.replaces, Some(shown));
        assert_eq!(single.event.start, soon(14, 19));

        let third = calendars.delete(id, &event, soon(21, 18), Scope::This);
        third.await.expect("cancels one date");
        let whole = stored(id, &event).await;
        has(&whole, &guest);
        assert_eq!(whole.event.except, [soon(21, 18)]);

        let gone = calendars.delete(id, &event, soon(7, 18), Scope::All).await;
        gone.expect("cancels all of it");
        for one in [&event, &alone] {
            assert!(calendars.event(id, one).await.is_err());
        }
    })
    .await;
}
