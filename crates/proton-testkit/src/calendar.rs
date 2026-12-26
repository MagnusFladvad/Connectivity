//! A calendar that belongs to the tests.

use std::panic::{AssertUnwindSafe, resume_unwind};

use accounts_client::App;
use futures_util::FutureExt;
use proton_api::{ApiClient, ApiError, CalendarEventId, EVENTS_PAGE, EventSync, IMPORT_BATCH};
use proton_calendar::{
    CalendarDetails, CalendarError, CalendarId, CalendarInfo, Calendars, Kind, NewCalendarDetails,
};

use crate::TestAccount;

/// How the names of all calendars that tests make start.
const PREFIX: &str = "Connectivity test";
/// Proton's code when an account has no room for one more calendar.
const TOO_MANY: i64 = 2011;

/// The details of a new calendar for a test. Its name shows where it is from.
#[must_use]
pub fn new_test_calendar() -> NewCalendarDetails {
    NewCalendarDetails {
        name: format!("{PREFIX} {:08x}", rand::random::<u32>()),
        about: "Made by a test".to_owned(),
        color: "#8080FF".to_owned(),
        address: None,
        link: None,
    }
}

/// Whether a test made this calendar, so that tests may change it.
#[must_use]
pub fn is_test_calendar(calendar: &CalendarInfo) -> bool {
    calendar.name.starts_with(PREFIX) && matches!(calendar.kind, Kind::Own | Kind::Subscribed)
}

/// An empty calendar for a test, with a new name. An earlier test's is used
/// again if there is one: Proton wants the password for deleting a calendar,
/// and lets a free account have three.
///
/// # Panics
///
/// If the calendar can't be made or emptied.
pub async fn test_calendar(account: &TestAccount) -> CalendarId {
    let made = reused_or_made(account, None).await;
    made.expect("the test calendar is made")
}

async fn reused_or_made(
    account: &TestAccount,
    besides: Option<&CalendarId>,
) -> Result<CalendarId, CalendarError> {
    let (api, keys) = account.proton().await;
    let calendars = Calendars::new(api.clone(), keys);
    let old = calendars
        .calendars()
        .await?
        .into_iter()
        .find(|one| one.kind == Kind::Own && is_test_calendar(one) && Some(&one.id) != besides);
    let new = new_test_calendar();
    let Some(old) = old else {
        return calendars.create_calendar(&new).await;
    };
    let all = event_ids(&api, &old.id).await?;
    delete_events(&api, &old.id, all).await?;
    let details = CalendarDetails {
        name: Some(new.name),
        about: Some(new.about),
        color: Some(new.color),
        shown: Some(true),
    };
    calendars.change_calendar(&old.id, &details).await?;
    Ok(old.id)
}

/// Runs a part of a test with a second calendar. If the account has no room
/// for another of the tests, that is the account's own one: what was in it is
/// left alone, and what the test adds is deleted again.
///
/// # Panics
///
/// If the part does, or if there is no second calendar.
pub async fn with_second_calendar(
    account: &TestAccount,
    first: &CalendarId,
    part: impl AsyncFnOnce(&CalendarId),
) {
    let id = match reused_or_made(account, Some(first)).await {
        Err(CalendarError::Api(error)) if error.code() == Some(TOO_MANY) => {
            own_calendar(account, first).await
        }
        made => made.expect("the second calendar is made"),
    };
    let (api, _) = account.proton().await;
    let before = event_ids(&api, &id).await.expect("lists the events");
    let outcome = AssertUnwindSafe(part(&id)).catch_unwind().await;
    let mut added = event_ids(&api, &id).await.expect("lists the events");
    added.retain(|event| !before.contains(event));
    let deleted = delete_events(&api, &id, added).await;
    deleted.expect("what the test added is deleted");
    if let Err(panic) = outcome {
        resume_unwind(panic);
    }
}

/// A calendar of the account that is no test's.
async fn own_calendar(account: &TestAccount, besides: &CalendarId) -> CalendarId {
    let (api, keys) = account.proton().await;
    let there = Calendars::new(api, keys).calendars().await;
    let there = there.expect("lists the calendars");
    let own = there
        .into_iter()
        .find(|one| one.kind == Kind::Own && one.writable && one.id != *besides);
    own.expect("the account has a calendar of its own").id
}

async fn event_ids(api: &ApiClient, id: &CalendarId) -> Result<Vec<CalendarEventId>, ApiError> {
    let mut events = Vec::new();
    for page in 0.. {
        let found = api.all_calendar_events(id, page).await?;
        let count = found.len();
        events.extend(found.into_iter().map(|event| event.id));
        if count < EVENTS_PAGE {
            break;
        }
    }
    Ok(events)
}

async fn delete_events(
    api: &ApiClient,
    id: &CalendarId,
    events: Vec<CalendarEventId>,
) -> Result<(), ApiError> {
    if events.is_empty() {
        return Ok(());
    }
    let deletions = events.into_iter().map(|id| EventSync::Delete {
        id,
        deletion_reason: 0,
    });
    let events: Vec<EventSync> = deletions.collect();
    let opened = api.calendar_bootstrap(id).await?;
    let member = &opened.members.first().expect("the account is in it").id;
    for batch in events.chunks(IMPORT_BATCH) {
        for result in api.sync_calendar_events(id, member, false, batch).await? {
            result?;
        }
    }
    Ok(())
}

/// Runs a test in a [calendar of the tests](test_calendar). Nothing outside it
/// is touched. The next test empties it, also when this one fails, and
/// `live_delete.rs` in `proton-calendar` deletes it.
///
/// # Panics
///
/// If the test does, or if there can't be a calendar for it.
pub async fn in_test_calendar(test: impl AsyncFnOnce(&Calendars, &CalendarId)) {
    let account = TestAccount::find(App::Calendar).await;
    let id = test_calendar(&account).await;
    let (api, keys) = account.proton().await;
    test(&Calendars::new(api, keys), &id).await;
}
