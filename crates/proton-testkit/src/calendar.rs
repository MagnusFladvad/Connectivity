//! A calendar of its own for each test.

use std::panic::{AssertUnwindSafe, resume_unwind};

use accounts_client::App;
use futures_util::FutureExt;
use proton_calendar::{CalendarId, Calendars, NewCalendarDetails};

use crate::TestAccount;

/// The details of a new calendar for a test. Its name shows where it is from.
#[must_use]
pub fn new_test_calendar() -> NewCalendarDetails {
    NewCalendarDetails {
        name: format!("Connectivity test {:08x}", rand::random::<u32>()),
        about: "Made by a test, which deletes it".to_owned(),
        color: "#8080FF".to_owned(),
        address: None,
        link: None,
    }
}

/// Runs a test in a new calendar in the test account, and then deletes that
/// calendar with everything in it, also when the test fails. Nothing outside
/// it is touched.
///
/// # Panics
///
/// If the test does, or if the calendar can't be made or deleted. Proton lets
/// a free account have three calendars.
pub async fn in_test_calendar(test: impl AsyncFnOnce(&Calendars, &CalendarId)) {
    let (api, keys) = TestAccount::find(App::Calendar).await.proton().await;
    let calendars = Calendars::new(api, keys);
    let new = new_test_calendar();
    let made = calendars.create_calendar(&new).await;
    let id = made.expect("the test calendar is made");
    let outcome = AssertUnwindSafe(test(&calendars, &id)).catch_unwind().await;
    let deleted = calendars.delete_calendar(&id).await;
    if let Err(error) = &deleted {
        eprintln!("\"{}\" is still in the test account: {error}", new.name);
    }
    if let Err(panic) = outcome {
        resume_unwind(panic);
    }
    deleted.expect("the test calendar is deleted");
}
