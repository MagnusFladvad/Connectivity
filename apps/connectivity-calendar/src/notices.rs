//! Alerts of events as notices on the desktop, while the window is open.
//! Emails come from the service itself.

use calendar_data::{Alert, By, Tz};
use chrono::{DateTime, Duration, Utc};

use crate::{Hub, Shown, Usual, words};

/// How far ahead events are looked at: an alert can come this much before.
const AHEAD: i64 = 14;

/// An alert to show: a title and a text.
pub(crate) type Notice = (String, String);

/// The alerts of an event that are due after `from` and no later than `to`.
fn due(shown: &Shown, usual: &[Alert], from: DateTime<Utc>, to: DateTime<Utc>, zone: Tz) -> bool {
    let event = &shown.entry.event;
    let start = event.start.instant(zone);
    let alerts = event.alerts.as_deref().unwrap_or(usual);
    let mut notices = alerts.iter().filter(|alert| alert.by == By::Notification);
    !event.cancelled
        && notices.any(|alert| {
            let time = start - Duration::minutes(alert.before);
            from < time && time <= to
        })
}

/// The alerts that became due after `from`.
pub(crate) async fn since(hub: &Hub, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Notice> {
    let zone = hub.settings().zone();
    let today = to.with_timezone(&zone).date_naive();
    let ahead = today + Duration::days(AHEAD);
    // Alerts can also come after the start.
    let found = hub.events(today - Duration::days(1), ahead, zone, None);
    let found = match found.await {
        Ok(found) => found.found,
        Err(problem) => {
            tracing::info!(%problem, "can't look for alerts");
            return Vec::new();
        }
    };
    let mut notices = Vec::new();
    let mut known: Vec<(Shown, Usual)> = Vec::new();
    for shown in found {
        if !shown.account.notify {
            continue;
        }
        let same = |(one, _): &&(Shown, Usual)| {
            one.account.id == shown.account.id && one.calendar.id == shown.calendar.id
        };
        let usual = if let Some((_, usual)) = known.iter().find(same) {
            usual.clone()
        } else {
            let Ok(service) = hub.service(&shown.account.id).await else {
                continue;
            };
            let Ok(usual) = service.usual_lately(&shown.calendar.id).await else {
                continue;
            };
            known.push((shown.clone(), usual.clone()));
            usual
        };
        let event = &shown.entry.event;
        let usual = if event.all_day() {
            &usual.day_alerts
        } else {
            &usual.alerts
        };
        if due(&shown, usual, from, to, zone) {
            let mut text = words::when(event, zone);
            if !event.place.is_empty() {
                text = format!("{text}\n{}", event.place);
            }
            notices.push((words::title(event).to_owned(), text));
        }
    }
    notices
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Moment;
    use crate::testing::{day, shown, time};

    #[test]
    fn an_alert_is_due_once() {
        let zone = Tz::Europe__Oslo;
        let at = |text: &str| time(text).instant(zone);
        let mut one = shown("x", time("2027-01-14 18:00"), time("2027-01-14 19:00"));
        let usual = [Alert::notification(15)];
        let is_due = |one: &Shown, from: &str, to: &str| due(one, &usual, at(from), at(to), zone);
        assert!(!is_due(&one, "2027-01-14 17:44", "2027-01-14 17:44"));
        assert!(is_due(&one, "2027-01-14 17:44", "2027-01-14 17:45"));
        assert!(!is_due(&one, "2027-01-14 17:45", "2027-01-14 17:46"));
        one.entry.event.alerts = Some(Vec::new());
        assert!(!is_due(&one, "2027-01-14 17:44", "2027-01-14 17:45"));
        let mail = Alert {
            by: By::Email,
            before: 15,
        };
        one.entry.event.alerts = Some(vec![mail]);
        assert!(!is_due(&one, "2027-01-14 17:44", "2027-01-14 17:45"));
        // Whole days count from midnight where the user is.
        let (first, after) = (day("2027-01-14"), day("2027-01-15"));
        let mut trip = shown("x", Moment::Day(first), Moment::Day(after));
        trip.entry.event.alerts = Some(vec![Alert::notification(-540)]);
        assert!(is_due(&trip, "2027-01-14 08:59", "2027-01-14 09:00"));
        trip.entry.event.cancelled = true;
        assert!(!is_due(&trip, "2027-01-14 08:59", "2027-01-14 09:00"));
    }
}
