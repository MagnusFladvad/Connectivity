//! What Calendar knows as JSON, for scripts and assistants alike.

use accounts_client::{AccountInfo, App};
use calendar_data::{Alert, Moment, Role, Tz};
use serde_json::{Value, json};

use crate::input::written_alert;
use crate::{Calendar, Kind, Shown, Together, Usual, words, written, written_calendar};

/// An account.
#[must_use]
pub fn account(account: &AccountInfo) -> Value {
    json!({
        "id": account.id,
        "name": account.name,
        "address": account.email,
        "service": account.service.name(),
        "usable": account.state == account_guard::State::Active,
        "default": account.is_default(App::Calendar),
        "in_combined_views": account.in_combined,
    })
}

/// A calendar.
#[must_use]
pub fn calendar(account: &AccountInfo, calendar: &Calendar) -> Value {
    json!({
        "id": written_calendar(&account.id, &calendar.id),
        "account": account.title(),
        "name": calendar.name,
        "about": calendar.about,
        "color": calendar.color,
        "shown": calendar.shown,
        "kind": match calendar.kind {
            Kind::Own => "own",
            Kind::Shared => "shared",
            Kind::Followed => "followed",
            Kind::Holidays => "holidays",
        },
        "owner": calendar.owner,
        "address": calendar.address,
        "writable": calendar.writable,
        "usable": calendar.usable,
        "default": calendar.is_default,
    })
}

/// Calendars of several accounts, and which couldn't answer.
#[must_use]
pub fn calendars(answer: &Together<(AccountInfo, Calendar)>) -> Value {
    let found = answer.found.iter();
    json!({
        "calendars": found.map(|(of, one)| calendar(of, one)).collect::<Vec<_>>(),
        "failed": failed(answer),
    })
}

fn failed<T>(answer: &Together<T>) -> Value {
    let failed = answer.failed.iter();
    failed
        .map(|(name, problem)| json!({ "name": name, "problem": problem.to_string() }))
        .collect()
}

/// A start or an end: a day, or a time with its offset.
fn moment(moment: Moment, zone: Tz) -> String {
    match moment {
        Moment::Day(day) => day.to_string(),
        Moment::Time(..) => moment.instant(zone).with_timezone(&zone).to_rfc3339(),
    }
}

fn alerts(alerts: &[Alert], all_day: bool) -> Vec<String> {
    let alerts = alerts.iter();
    alerts.map(|one| written_alert(*one, all_day)).collect()
}

/// An event in a list, with its times in `zone`.
#[must_use]
pub fn event(shown: &Shown, zone: Tz) -> Value {
    let event = &shown.entry.event;
    let mut value = json!({
        "id": written(shown),
        "title": event.title,
        "start": moment(event.start, zone),
        "all_day": event.all_day(),
        "account": shown.account.title(),
        "calendar": shown.calendar.name,
    });
    if event.all_day() {
        value["last_day"] = json!(words::last_day(event, zone).to_string());
    } else {
        value["end"] = json!(moment(event.end, zone));
    }
    if !event.place.is_empty() {
        value["where"] = json!(event.place);
    }
    if event.repeat.is_some() || event.replaces.is_some() {
        value["repeats"] = json!(true);
    }
    if event.cancelled {
        value["cancelled"] = json!(true);
    }
    if let Some(why) = &shown.entry.unreadable {
        value["unreadable"] = json!(why);
    }
    value
}

/// Everything about an event.
#[must_use]
pub fn whole_event(shown: &Shown, zone: Tz) -> Value {
    let one = &shown.entry.event;
    let mut value = event(shown, zone);
    value["note"] = json!(one.note);
    value["where"] = json!(one.place);
    value["zone"] = json!(one.start.zone().map(Tz::name));
    value["repeats"] = json!(
        one.repeat
            .as_ref()
            .map(|repeat| words::repeats(repeat, one.start))
    );
    value["rule"] = json!(one.repeat.as_ref().map(ToString::to_string));
    value["changed_repeat"] = json!(one.replaces.is_some());
    value["organizer"] = json!(one.organizer.as_ref().map(|person| &person.email));
    let people = one.people.iter().map(|person| {
        json!({
            "address": person.email,
            "name": person.name,
            "optional": person.optional,
            "answer": words::answer(person.answer),
        })
    });
    value["people"] = people.collect();
    // `null` for what is usual in the calendar.
    value["alerts"] = json!(one.alerts.as_ref().map(|all| alerts(all, one.all_day())));
    value["color"] = json!(one.color);
    value["video_call"] = json!(one.call());
    value["writable"] = json!(shown.can_change());
    value["doubt"] = json!(shown.entry.doubt);
    if let Role::Guest(answer) = shown.entry.role {
        value["your_answer"] = json!(words::answer(answer));
    }
    value
}

/// Events of several accounts, and which couldn't answer.
#[must_use]
pub fn events(answer: &Together<Shown>, zone: Tz) -> Value {
    let found = answer.found.iter();
    json!({
        "zone": zone.name(),
        "events": found.map(|one| event(one, zone)).collect::<Vec<_>>(),
        "failed": failed(answer),
    })
}

/// What is usual for a calendar's events.
#[must_use]
pub fn usual(usual: &Usual) -> Value {
    json!({
        "minutes": usual.minutes,
        "alerts": alerts(&usual.alerts, false),
        "whole_day_alerts": alerts(&usual.day_alerts, true),
    })
}

/// What became of an import.
#[must_use]
pub fn imported(imported: &crate::Imported) -> Value {
    let left_out = imported.left_out.iter();
    json!({
        "added": imported.added,
        "without_people": imported.without_people,
        "left_out": left_out
            .map(|(title, why)| json!({ "title": title, "why": why }))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{day, shown, time};

    #[test]
    fn times_say_their_offset_and_whole_days_their_last_day() {
        let one = shown("Dinner", time("2027-01-14 18:00"), time("2027-01-14 20:00"));
        let value = event(&one, Tz::Asia__Tokyo);
        assert_eq!(value["start"], "2027-01-15T02:00:00+09:00");
        assert_eq!(value["end"], "2027-01-15T04:00:00+09:00");
        assert_eq!(value["calendar"], "Personal");
        let (first, after) = (day("2027-01-14"), day("2027-01-16"));
        let trip = shown("Trip", Moment::Day(first), Moment::Day(after));
        let value = event(&trip, Tz::Asia__Tokyo);
        assert_eq!(value["start"], "2027-01-14");
        assert_eq!(value["last_day"], "2027-01-15");
        assert_eq!(value["end"], Value::Null);
    }
}
