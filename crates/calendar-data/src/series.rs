//! The repeats of an event, and changing one, the later ones or all of them.

use chrono::{Duration, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;

use crate::{Ends, Event, Moment};

/// One time that an event takes place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occurrence {
    /// When it starts.
    pub start: Moment,
    /// When it is over; for whole days, the day after the last.
    pub end: Moment,
    /// Which one it is, from 1. Repeats that are left out count too.
    pub number: u32,
}

/// Which repeats a change is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Only this one.
    This,
    /// This one and those after it.
    Later,
    /// All.
    All,
}

/// The times an event takes place on the days from `first` to `last`, as seen
/// in `zone`. Repeats that other events replace are not taken out.
#[must_use]
pub fn occurrences(event: &Event, first: NaiveDate, last: NaiveDate, zone: Tz) -> Vec<Occurrence> {
    let from = first.and_time(NaiveTime::MIN);
    let to = last.and_time(NaiveTime::MIN) + Duration::days(1);
    // No zone is further from another than this.
    let latest = to + Duration::days(2);
    let times = match &event.repeat {
        Some(repeat) if event.replaces.is_none() => repeat.clock_times(event.start),
        _ => vec![event.start.clock()],
    };
    let mut found = Vec::new();
    for (number, clock) in (1..).zip(times) {
        if clock > latest {
            break;
        }
        let start = event.start.at(clock);
        if event.except.iter().any(|left_out| same(*left_out, start)) {
            continue;
        }
        let end = end_of(event, start);
        let (begins, ends) = (start.seen_in(zone), end.seen_in(zone));
        if begins < to && (ends > from || (ends == begins && begins >= from)) {
            found.push(Occurrence { start, end, number });
        }
    }
    found
}

/// Whether two starts are the same repeat, in whatever zone they are written.
#[must_use]
pub fn same(one: Moment, other: Moment) -> bool {
    one.is_day() == other.is_day() && one.instant(Tz::UTC) == other.instant(Tz::UTC)
}

/// The end of the repeat that starts then.
fn end_of(event: &Event, start: Moment) -> Moment {
    match (start, event.end) {
        (Moment::Time(..), Moment::Time(_, zone)) => {
            let end = start.instant(Tz::UTC) + event.length();
            Moment::Time(end.with_timezone(&zone).naive_local(), zone)
        }
        _ => start.at(start.clock() + event.length()),
    }
}

/// The event that is there instead of one of its repeats.
#[must_use]
pub fn change_one(event: &Event, one: &Occurrence, mut changed: Event) -> Event {
    changed.uid.clone_from(&event.uid);
    changed.replaces = Some(one.start);
    changed.repeat = None;
    changed.except.clear();
    changed.sequence = Some(event.sequence.unwrap_or(0) + 1);
    changed.stamp = Utc::now();
    changed
}

/// The event without this repeat and those after it. `None` if none is left.
#[must_use]
pub fn end_before(event: &Event, one: &Occurrence) -> Option<Event> {
    if one.number <= 1 {
        return None;
    }
    let mut shorter = event.clone();
    let repeat = shorter.repeat.as_mut()?;
    repeat.ends = match repeat.ends {
        Ends::After(_) => Ends::After(one.number - 1),
        Ends::Never | Ends::Until(_) => {
            let day = one.start.clock().date() - Duration::days(1);
            Ends::Until(match one.start {
                Moment::Day(_) => Moment::Day(day),
                Moment::Time(_, zone) => {
                    let last = day.and_time(NaiveTime::MIN) + Duration::seconds(24 * 3600 - 1);
                    Moment::Time(last, zone)
                }
            })
        }
    };
    shorter.stamp = Utc::now();
    shorter.sequence = Some(event.sequence.map_or(0, |sequence| sequence + 1));
    Some(shorter)
}

/// The event that goes on, changed, from this repeat. It needs a name of its
/// own, `uid`.
#[must_use]
pub fn change_later(event: &Event, one: &Occurrence, mut changed: Event, uid: String) -> Event {
    let before = event.repeat.as_ref().map(|repeat| repeat.ends);
    if let Some(repeat) = changed.repeat.as_mut()
        && let Ends::After(times) = repeat.ends
        && before == Some(repeat.ends)
    {
        // Those that have been count.
        repeat.ends = Ends::After(times.saturating_sub(one.number - 1).max(1));
    }
    follow(&mut changed, one.start);
    changed.uid = uid;
    changed.replaces = None;
    changed.except.clear();
    changed.sequence = Some(0);
    changed.stamp = Utc::now();
    changed
}

/// All repeats, changed as this one was. The second answer is whether repeats
/// that were changed or left out before still fit: they don't once the times
/// are others.
#[must_use]
pub fn change_all(event: &Event, one: &Occurrence, mut changed: Event) -> (Event, bool) {
    let same_kind = changed.start.is_day() == event.start.is_day();
    let mut before = event.clone();
    before.repeat = event
        .repeat
        .clone()
        .map(|repeat| repeat.settled(event.start));
    let repeat = changed
        .repeat
        .clone()
        .map(|repeat| repeat.settled(one.start));
    let keeps = same_kind
        && same(changed.start, one.start)
        && changed.length() == event.length()
        && changed.start.zone() == event.start.zone()
        && repeat == before.repeat;
    let moved = changed.start.clock() - one.start.clock();
    let length = changed.length();
    follow(&mut changed, one.start);
    changed.start = changed.start.at(event.start.clock() + moved);
    changed.end = match (changed.start, changed.end) {
        (Moment::Time(..), Moment::Time(_, zone)) => {
            let end = changed.start.instant(Tz::UTC) + length;
            Moment::Time(end.with_timezone(&zone).naive_local(), zone)
        }
        (start, _) => start.at(start.clock() + length),
    };
    changed.uid.clone_from(&event.uid);
    changed.replaces = None;
    changed.except = if keeps {
        event.except.clone()
    } else {
        Vec::new()
    };
    let sequence = event.sequence.unwrap_or(0);
    changed.sequence = Some(if keeps { sequence } else { sequence + 1 });
    changed.stamp = Utc::now();
    (changed, keeps)
}

/// Lets the repeat follow an event that was moved from this start, and its end
/// fit the event's kind.
fn follow(changed: &mut Event, from: Moment) {
    let to = changed.start;
    let Some(mut repeat) = changed.repeat.take() else {
        return;
    };
    repeat = repeat
        .moved(from.clock().date(), to.clock().date())
        .settled(to);
    if let Ends::Until(until) = repeat.ends {
        let mut last = match (until, from.zone()) {
            (Moment::Day(day), _) => day,
            (time, zone) => time.seen_in(zone.unwrap_or(Tz::UTC)).date(),
        };
        // An event moved to after its end takes place once.
        last = last.max(to.clock().date());
        repeat.ends = Ends::Until(last_moment(last, to));
    }
    changed.repeat = Some(repeat);
}

/// The end of a day, as the end of a repeat of an event that starts at `start`.
fn last_moment(day: NaiveDate, start: Moment) -> Moment {
    match start {
        Moment::Day(_) => Moment::Day(day),
        Moment::Time(_, zone) => {
            let last = day.and_time(NaiveTime::MIN) + Duration::seconds(24 * 3600 - 1);
            Moment::Time(last, zone)
        }
    }
}

impl Ends {
    /// An end after this day, for an event that starts at `start`.
    #[must_use]
    pub fn on(day: NaiveDate, start: Moment) -> Self {
        Self::Until(last_moment(day, start))
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDateTime;

    use super::*;
    use crate::Repeat;

    fn time(text: &str) -> Moment {
        let clock = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("works");
        Moment::Time(clock, Tz::Europe__Oslo)
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().expect("works")
    }

    /// Thursdays from 18:00 to 20:00, from 14 January 2027.
    fn dinner(rule: &str) -> Event {
        let mut event = Event::new(
            "a".to_owned(),
            time("2027-01-14 18:00"),
            time("2027-01-14 20:00"),
        );
        event.repeat = Some(rule.parse::<Repeat>().expect("works"));
        event
    }

    fn starts(event: &Event) -> Vec<String> {
        let found = occurrences(
            event,
            day("2027-01-01"),
            day("2027-02-28"),
            Tz::Europe__Oslo,
        );
        let shown = found.iter().map(|o| o.start.clock().format("%m-%d %H:%M"));
        shown.map(|start| start.to_string()).collect()
    }

    /// The repeat with this number.
    fn number(event: &Event, number: usize) -> Occurrence {
        occurrences(
            event,
            day("2027-01-01"),
            day("2027-12-31"),
            Tz::Europe__Oslo,
        )[number - 1]
    }

    /// The event as the user sees this repeat of it, to change it.
    fn opened(event: &Event, one: &Occurrence) -> Event {
        Event {
            start: one.start,
            end: one.end,
            ..event.clone()
        }
    }

    #[test]
    fn an_event_is_on_every_day_it_touches() {
        let mut night = dinner("FREQ=WEEKLY;COUNT=1");
        night.end = time("2027-01-15 02:00");
        for (shown, there) in [
            ("2027-01-13", false),
            ("2027-01-14", true),
            ("2027-01-15", true),
            ("2027-01-16", false),
        ] {
            let found = occurrences(&night, day(shown), day(shown), Tz::Europe__Oslo);
            assert_eq!(!found.is_empty(), there, "{shown}");
        }
        // 02:00 in Oslo is the day before in New York.
        let day = day("2027-01-15");
        assert!(occurrences(&night, day, day, Tz::America__New_York).is_empty());
    }

    #[test]
    fn a_repeat_that_is_left_out_is_gone_but_counts() {
        let mut event = dinner("FREQ=WEEKLY;COUNT=4");
        event.except = vec![Moment::Time(
            time("2027-01-21 18:00").instant(Tz::UTC).naive_utc(),
            Tz::UTC,
        )];
        assert_eq!(
            starts(&event),
            ["01-14 18:00", "01-28 18:00", "02-04 18:00"]
        );
        assert_eq!(number(&event, 2).number, 3);
    }

    #[test]
    fn an_event_can_end_before_a_repeat() {
        let counted = dinner("FREQ=WEEKLY;COUNT=5");
        let shorter = end_before(&counted, &number(&counted, 3)).expect("works");
        assert_eq!(starts(&shorter), ["01-14 18:00", "01-21 18:00"]);
        let endless = dinner("FREQ=WEEKLY");
        let shorter = end_before(&endless, &number(&endless, 3)).expect("works");
        assert_eq!(starts(&shorter), ["01-14 18:00", "01-21 18:00"]);
        assert_eq!(
            shorter.repeat.expect("works").to_string(),
            "FREQ=WEEKLY;UNTIL=20270127T225959Z"
        );
        assert_eq!(end_before(&endless, &number(&endless, 1)), None);
    }

    #[test]
    fn the_later_ones_can_change_alone() {
        let event = dinner("FREQ=WEEKLY;COUNT=5");
        let third = number(&event, 3);
        let mut changed = opened(&event, &third);
        changed.start = time("2027-01-29 19:00");
        changed.end = time("2027-01-29 20:00");
        let later = change_later(&event, &third, changed, "b".to_owned());
        assert_eq!(
            starts(&later),
            ["01-29 19:00", "02-05 19:00", "02-12 19:00"]
        );
        assert_eq!(later.uid, "b");
    }

    #[test]
    fn all_can_change_from_any_of_them() {
        let mut event = dinner("FREQ=WEEKLY;COUNT=4;BYDAY=TH");
        event.except = vec![time("2027-01-21 18:00")];
        let second = number(&event, 2);

        let mut renamed = opened(&event, &second);
        renamed.title = "Lunch".to_owned();
        let (all, keeps) = change_all(&event, &second, renamed);
        assert!(keeps);
        assert_eq!(starts(&all), starts(&event));
        assert_eq!(all.start, event.start);

        let mut moved = opened(&event, &second);
        moved.start = time("2027-01-29 19:00");
        moved.end = time("2027-01-29 22:00");
        let (all, keeps) = change_all(&event, &second, moved);
        assert!(!keeps);
        assert_eq!(all.length(), Duration::hours(3));
        assert_eq!(
            starts(&all),
            ["01-15 19:00", "01-22 19:00", "01-29 19:00", "02-05 19:00"]
        );
    }

    #[test]
    fn an_event_can_become_one_of_whole_days() {
        let event = dinner("FREQ=WEEKLY;UNTIL=20270128T225959Z");
        let first = number(&event, 1);
        let mut changed = opened(&event, &first);
        changed.start = Moment::Day(day("2027-01-14"));
        changed.end = Moment::Day(day("2027-01-15"));
        let (all, _) = change_all(&event, &first, changed);
        all.check().expect("works");
        assert_eq!(starts(&all).len(), 3);
        assert_eq!(
            all.repeat.expect("works").to_string(),
            "FREQ=WEEKLY;UNTIL=20270128"
        );
    }

    #[test]
    fn one_can_be_replaced() {
        let event = dinner("FREQ=WEEKLY");
        let second = number(&event, 2);
        let mut changed = opened(&event, &second);
        changed.start = time("2027-01-22 18:00");
        changed.end = time("2027-01-22 20:00");
        let one = change_one(&event, &second, changed);
        assert_eq!(one.replaces, Some(second.start));
        assert_eq!(starts(&one), ["01-22 18:00"]);
        assert_eq!((one.uid.as_str(), one.sequence), ("a", Some(1)));
    }
}
