//! A calendar that belongs to the tests.

use accounts_client::App;
use proton_api::{ApiClient, ApiError, EVENTS_PAGE, EventSync, IMPORT_BATCH};
use proton_calendar::{
    CalendarDetails, CalendarId, CalendarInfo, Calendars, Kind, NewCalendarDetails,
};

use crate::TestAccount;

/// How the names of all calendars that tests make start.
const PREFIX: &str = "Connectivity test";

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
/// again if there is one, other than `besides`: Proton wants the password for
/// deleting a calendar, and lets a free account have three.
///
/// # Panics
///
/// If the calendar can't be made or emptied.
pub async fn test_calendar(account: &TestAccount, besides: Option<&CalendarId>) -> CalendarId {
    let (api, keys) = account.proton().await;
    let calendars = Calendars::new(api.clone(), keys);
    let there = calendars.calendars().await.expect("lists the calendars");
    let old = there
        .into_iter()
        .find(|one| one.kind == Kind::Own && is_test_calendar(one) && Some(&one.id) != besides);
    let new = new_test_calendar();
    let Some(old) = old else {
        let made = calendars.create_calendar(&new).await;
        return made.expect("the test calendar is made");
    };
    empty(&api, &old.id)
        .await
        .expect("the test calendar is emptied");
    let details = CalendarDetails {
        name: Some(new.name),
        about: Some(new.about),
        color: Some(new.color),
        shown: Some(true),
    };
    let changed = calendars.change_calendar(&old.id, &details).await;
    changed.expect("the test calendar is as new");
    old.id
}

/// Deletes every event in a calendar of the tests.
async fn empty(api: &ApiClient, id: &CalendarId) -> Result<(), ApiError> {
    let mut events = Vec::new();
    for page in 0.. {
        let found = api.all_calendar_events(id, page).await?;
        let count = found.len();
        events.extend(found.into_iter().map(|event| EventSync::Delete {
            id: event.id,
            deletion_reason: 0,
        }));
        if count < EVENTS_PAGE {
            break;
        }
    }
    if events.is_empty() {
        return Ok(());
    }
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
    let id = test_calendar(&account, None).await;
    let (api, keys) = account.proton().await;
    test(&Calendars::new(api, keys), &id).await;
}
