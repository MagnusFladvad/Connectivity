//! Where events go on a day's hours, side by side when they overlap.

use calendar_data::Tz;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

use crate::Shown;

const DAY: i64 = 24 * 60;
/// What a shorter event takes, so that it can be read and hit.
const SHORTEST: i64 = 30;

/// An event's place on a day, in minutes and in lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    /// Which event of the list.
    pub index: usize,
    /// Where it starts, in minutes after midnight.
    pub top: i64,
    /// How many minutes it takes.
    pub height: i64,
    /// Which lane it is in, from 0.
    pub lane: usize,
    /// How many lanes share its width.
    pub lanes: usize,
}

/// Whether an event takes hours of its days, rather than whole ones.
pub(super) fn has_hours(shown: &Shown, zone: Tz) -> bool {
    let event = &shown.entry.event;
    let length = event.end.seen_in(zone) - event.start.seen_in(zone);
    !event.all_day() && length.num_minutes() < DAY
}

fn minutes_into(day: NaiveDate, time: NaiveDateTime) -> i64 {
    (time - day.and_time(NaiveTime::MIN))
        .num_minutes()
        .clamp(0, DAY)
}

/// Whether an event is on a day, as seen in `zone`.
pub(super) fn is_on(shown: &Shown, day: NaiveDate, zone: Tz) -> bool {
    let event = &shown.entry.event;
    let first = event.start.seen_in(zone).date();
    (first..=crate::words::last_day(event, zone)).contains(&day)
}

/// Places the events with hours on a day. `events` are in order of their start.
pub(super) fn place(events: &[Shown], day: NaiveDate, zone: Tz) -> Vec<Placed> {
    let mut placed: Vec<Placed> = Vec::new();
    // Events that touch each other share the width.
    let (mut group, mut group_ends, mut lanes) = (0, 0, Vec::<i64>::new());
    for (index, shown) in events.iter().enumerate() {
        if !has_hours(shown, zone) || !is_on(shown, day, zone) {
            continue;
        }
        let event = &shown.entry.event;
        let top = minutes_into(day, event.start.seen_in(zone)).min(DAY - SHORTEST);
        let bottom = minutes_into(day, event.end.seen_in(zone)).max(top + SHORTEST);
        if top >= group_ends {
            group = placed.len();
            lanes.clear();
        }
        let lane = lanes.iter().position(|ends| *ends <= top);
        let lane = lane.unwrap_or_else(|| {
            lanes.push(0);
            lanes.len() - 1
        });
        lanes[lane] = bottom;
        group_ends = group_ends.max(bottom);
        placed.push(Placed {
            index,
            top,
            height: bottom - top,
            lane,
            lanes: 1,
        });
        for one in &mut placed[group..] {
            one.lanes = lanes.len();
        }
    }
    placed
}

/// The columns an event of whole days takes, of days from `first` on: the first
/// column, from 0, and how many.
pub(super) fn columns(shown: &Shown, first: NaiveDate, days: usize, zone: Tz) -> (usize, usize) {
    let event = &shown.entry.event;
    let start = event.start.seen_in(zone).date();
    let last = crate::words::last_day(event, zone);
    let column = |day: NaiveDate| {
        let after = usize::try_from((day - first).num_days()).unwrap_or(0);
        after.min(days.saturating_sub(1))
    };
    let (from, to) = (column(start), column(last));
    (from, to + 1 - from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Moment;
    use crate::testing::{day, shown, time};

    const OSLO: Tz = Tz::Europe__Oslo;

    fn at(from: &str, to: &str) -> Shown {
        shown(from, time(from), time(to))
    }

    #[test]
    fn events_at_the_same_time_are_side_by_side() {
        let events = [
            at("2027-01-14 09:00", "2027-01-14 11:00"),
            at("2027-01-14 10:00", "2027-01-14 12:00"),
            at("2027-01-14 11:00", "2027-01-14 13:00"),
            at("2027-01-14 13:00", "2027-01-14 14:00"),
        ];
        let placed = place(&events, day("2027-01-14"), OSLO);
        let lanes: Vec<_> = placed.iter().map(|one| (one.lane, one.lanes)).collect();
        assert_eq!(lanes, [(0, 2), (1, 2), (0, 2), (0, 1)]);
        assert_eq!((placed[0].top, placed[0].height), (540, 120));
        assert!(place(&events, day("2027-01-15"), OSLO).is_empty());
    }

    #[test]
    fn short_events_and_nights_stay_on_the_day() {
        let events = [
            at("2027-01-13 22:00", "2027-01-14 02:00"),
            at("2027-01-14 12:00", "2027-01-14 12:05"),
            at("2027-01-14 23:50", "2027-01-15 00:10"),
        ];
        let placed = place(&events, day("2027-01-14"), OSLO);
        let place_of: Vec<_> = placed.iter().map(|one| (one.top, one.height)).collect();
        assert_eq!(place_of, [(0, 120), (720, 30), (1410, 30)]);
    }

    #[test]
    fn whole_days_and_long_events_span_columns() {
        let trip = shown(
            "Trip",
            Moment::Day(day("2027-01-15")),
            Moment::Day(day("2027-01-17")),
        );
        assert!(!has_hours(&trip, OSLO));
        assert_eq!(columns(&trip, day("2027-01-11"), 7, OSLO), (4, 2));
        assert_eq!(columns(&trip, day("2027-01-16"), 7, OSLO), (0, 1));
        assert_eq!(columns(&trip, day("2027-01-15"), 1, OSLO), (0, 1));
        let ferry = at("2027-01-16 10:00", "2027-01-20 10:00");
        assert!(!has_hours(&ferry, OSLO));
        assert_eq!(columns(&ferry, day("2027-01-11"), 7, OSLO), (5, 2));
    }
}
