//! The calendar itself: a month, or some days with their hours.

use app_ui::parts::{Button, Icon, Look};
use calendar_data::{Moment, Tz};
use chrono::{Datelike, Duration, NaiveDate, Timelike, Utc};
use dioxus::prelude::*;

use super::detail::Detail;
use super::dialogs::Question;
use super::load::use_loaded;
use super::place_in_day::{columns, has_hours, is_on, place};
use super::stand_ins::{Notice, TitleBar, Views};
use super::{Failed, Shared, safe_color};
use crate::{Shown, View, words};

/// How many events a day of the month shows before "more".
const MOST: usize = 3;
/// The height of an hour, in rem.
const HOUR: f64 = 3.0;

/// All time zones that people use, by name.
pub(super) fn zones() -> impl Iterator<Item = Tz> {
    const OLD: [&str; 11] = [
        "Etc/", "US/", "Canada/", "Brazil/", "Chile/", "Mexico/", "SystemV/", "Cuba", "Egypt",
        "Israel", "Japan",
    ];
    let zones = calendar_data::TZ_VARIANTS.iter().copied();
    zones.filter(|zone| {
        let name = zone.name();
        name == "UTC" || (name.contains('/') && !OLD.iter().any(|old| name.starts_with(old)))
    })
}

#[component]
pub(super) fn CalendarPage() -> Element {
    let mut shared = Shared::use_it();
    let loaded = use_loaded(move |hub| {
        let starts = shared.settings.read().week_starts;
        let (first, last) = (shared.view)().days((shared.day)(), starts);
        let zone = shared.zone();
        async move { hub.events(first, last, zone, None).await }
    });
    // What the user picked may have changed, or be gone.
    use_effect(move || {
        let loaded = loaded.read();
        let Some(Ok(found)) = &*loaded else { return };
        let Some(picked) = shared.picked.peek().clone() else {
            return;
        };
        let now = found.found.iter().find(|one| is_same(one, &picked));
        if now != Some(&picked) {
            shared.picked.set(now.cloned());
        }
    });
    let loaded = loaded.read();
    let (events, failed) = match &*loaded {
        Some(Ok(found)) => (found.found.clone(), found.failed.clone()),
        Some(Err(problem)) => (Vec::new(), vec![("Accounts".to_owned(), problem.clone())]),
        None => (Vec::new(), Vec::new()),
    };
    let is_loading = loaded.is_none();
    let picked = (shared.picked)();
    rsx! {
        div { class: if picked.is_some() { "calendars picked" } else { "calendars" },
            div { class: "shown",
                CalendarBar {}
                NoCalendar {}
                if is_loading {
                    p { class: "loading", role: "status", "Loading…" }
                }
                Failed { failed }
                if (shared.view)() == View::Month {
                    Month { events }
                } else {
                    // A key, so that a day opens at its morning too.
                    for view in [(shared.view)()] {
                        Days { key: "{view:?}", events: events.clone() }
                    }
                }
            }
            if let Some(shown) = picked.clone() {
                Detail { shown }
            }
        }
    }
}

/// Whether both are the same repeat of the same event.
fn is_same(one: &Shown, other: &Shown) -> bool {
    one.entry.id == other.entry.id
        && one.calendar.id == other.calendar.id
        && one.entry.event.start == other.entry.event.start
}

/// Which days are shown, and how.
#[component]
fn CalendarBar() -> Element {
    let mut shared = Shared::use_it();
    let (view, day) = ((shared.view)(), (shared.day)());
    let starts = shared.settings.read().week_starts;
    let heading = words::heading(view, day, starts);
    let unit = view.name().to_lowercase();
    let views = View::ALL.map(|one| (one.name().to_owned(), one.name().to_owned()));
    rsx! {
        TitleBar { title: heading, live: true,
            Button {
                label: "Previous {unit}",
                look: Look::Bare,
                icon: Icon::Back,
                icon_only: true,
                onclick: move |()| shared.turn(false),
            }
            Button {
                label: "Today",
                onclick: move |()| {
                    let today = shared.today();
                    shared.day.set(today);
                },
            }
            Button {
                label: "Next {unit}",
                look: Look::Bare,
                icon: Icon::Next,
                icon_only: true,
                onclick: move |()| shared.turn(true),
            }
            Button { label: "Go to date", onclick: move |()| shared.ask(Question::GoTo) }
            span { class: "push" }
            Views {
                label: "View",
                options: views.to_vec(),
                chosen: view.name(),
                onchange: move |name: String| {
                    if let Some(view) = View::ALL.into_iter().find(|view| view.name() == name) {
                        shared.view.set(view);
                    }
                },
            }
        }
    }
}

/// What to do first where no calendar takes events, as in a new account.
#[component]
fn NoCalendar() -> Element {
    let shared = Shared::use_it();
    let calendars = shared.calendars.read();
    let takes_events = |(_, one): &(_, crate::Calendar)| one.takes_events();
    let is_missing = (shared.asked)()
        && calendars.failed.is_empty()
        && !calendars.found.iter().any(takes_events);
    if !is_missing {
        return rsx! {};
    }
    rsx! {
        Notice { title: "You have no calendar for your events yet",
            p { "Make one, and you can add events to it." }
            Button {
                label: "New calendar",
                look: Look::Primary,
                onclick: move |()| shared.ask(Question::NewCalendar(None)),
            }
        }
    }
}

/// An event in the calendar. `text` is what there is room for.
#[component]
fn EventButton(
    shown: Shown,
    zone: Tz,
    #[props(default)] style: String,
    children: Element,
) -> Element {
    let mut shared = Shared::use_it();
    let event = &shown.entry.event;
    let is_picked = shared
        .picked
        .read()
        .as_ref()
        .is_some_and(|picked| is_same(picked, &shown));
    let color = event.color.as_ref().unwrap_or(&shown.calendar.color);
    let color = safe_color(color).to_owned();
    let title = words::title(event);
    let cancelled = if event.cancelled { ", cancelled" } else { "" };
    let label = format!(
        "{title}, {}{cancelled}, {}",
        words::when(event, zone),
        words::calendar_in(&shown.calendar, &shown.account)
    );
    let class = if event.cancelled {
        "event cancelled"
    } else {
        "event"
    };
    rsx! {
        button {
            class,
            r#type: "button",
            style: "--color: {color}; {style}",
            "aria-label": "{label}",
            "aria-current": if is_picked { "true" },
            onclick: {
                let shown = shown.clone();
                move |event: MouseEvent| {
                    event.stop_propagation();
                    shared.picked.set(Some(shown.clone()));
                }
            },
            {children}
        }
    }
}

#[component]
fn Month(events: Vec<Shown>) -> Element {
    let shared = Shared::use_it();
    let settings = shared.settings.read().clone();
    let day = (shared.day)();
    let (first, last) = View::Month.days(day, settings.week_starts);
    let weeks = (last - first).num_days() / 7 + 1;
    rsx! {
        div { class: "scroll grid-of-days",
            table { class: "month", "aria-label": "{words::heading(View::Month, day, settings.week_starts)}",
                thead {
                    tr {
                        if settings.week_numbers {
                            th { class: "number", scope: "col", abbr: "Week", "Wk" }
                        }
                        for offset in 0..7 {
                            th { key: "{offset}", scope: "col",
                                "{(first + Duration::days(offset)).format(\"%a\")}"
                            }
                        }
                    }
                }
                tbody {
                    for week in 0..weeks {
                        tr { key: "{first + Duration::days(7 * week)}",
                            if settings.week_numbers {
                                th { class: "number", scope: "row",
                                    // The week that has its Thursday in it, as ISO 8601 counts.
                                    "{week_number(first + Duration::days(7 * week))}"
                                }
                            }
                            for offset in 0..7 {
                                MonthDay {
                                    key: "{offset}",
                                    date: first + Duration::days(7 * week + offset),
                                    events: on_day(&events, first + Duration::days(7 * week + offset), shared.zone()),
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn week_number(first: NaiveDate) -> u32 {
    let mut days = (0..7).map(|offset| first + Duration::days(offset));
    let thursday = days.find(|day| day.weekday() == chrono::Weekday::Thu);
    thursday.unwrap_or(first).iso_week().week()
}

fn on_day(events: &[Shown], day: NaiveDate, zone: Tz) -> Vec<Shown> {
    let events = events.iter().filter(|one| is_on(one, day, zone));
    events.cloned().collect()
}

#[component]
fn MonthDay(date: NaiveDate, events: Vec<Shown>) -> Element {
    let mut shared = Shared::use_it();
    let (chosen, zone) = ((shared.day)(), shared.zone());
    let is_today = shared.today() == date;
    // One more fits where "1 more" would be.
    let room = if events.len() > MOST + 1 {
        MOST
    } else {
        events.len()
    };
    let more = events.len() - room;
    let mut class = String::new();
    if date == chosen {
        class.push_str("chosen ");
    }
    if date.month() != chosen.month() {
        class.push_str("other");
    }
    rsx! {
        // The mouse's short way to "New event", which starts on the chosen day.
        td {
            class,
            onclick: move |_| {
                shared.day.set(date);
                shared.new_event();
            },
            button {
                class: "date",
                r#type: "button",
                "aria-label": "{words::day(date)}",
                "aria-current": if is_today { "date" },
                onclick: move |event| {
                    event.stop_propagation();
                    shared.show_day(date, View::Day);
                },
                "{date.day()}"
            }
            ul {
                for shown in events.into_iter().take(room) {
                    li { key: "{crate::written(&shown)}",
                        EventButton { shown: shown.clone(), zone, "{words::title(&shown.entry.event)}" }
                    }
                }
            }
            if more > 0 {
                button {
                    class: "more",
                    r#type: "button",
                    "aria-label": "{more} more on {words::day(date)}",
                    onclick: move |event| {
                        event.stop_propagation();
                        shared.show_day(date, View::Day);
                    },
                    "{more} more"
                }
            }
        }
    }
}

/// A week, some days or one, with their hours.
#[component]
fn Days(events: Vec<Shown>) -> Element {
    let shared = Shared::use_it();
    let starts = shared.settings.read().week_starts;
    let (first, last) = (shared.view)().days((shared.day)(), starts);
    let zone = shared.zone();
    let count = usize::try_from((last - first).num_days() + 1).unwrap_or(1);
    let days: Vec<NaiveDate> = first.iter_days().take(count).collect();
    let whole: Vec<Shown> = events
        .iter()
        .filter(|one| !has_hours(one, zone))
        .cloned()
        .collect();
    let (chosen, today) = ((shared.day)(), shared.today());
    let second = shared.settings.read().second_zone();
    let second = second.filter(|second| *second != zone);
    let clocks: Vec<Tz> = second.into_iter().chain([zone]).collect();
    let how_many = clocks.len();
    rsx! {
        div { class: "days", style: "--days: {count}; --clocks: {how_many}",
            div { class: "scroll grid-of-days",
                div { class: "top-of-days",
                div { class: "dates",
                    div { class: "clocks", "aria-hidden": "true",
                        if how_many > 1 {
                            for clock in clocks.clone() {
                                span { key: "{clock.name()}", title: clock.name(), "{words::zone_place(clock)}" }
                            }
                        }
                    }
                    for date in days.clone() {
                        button {
                            key: "{date}",
                            r#type: "button",
                            class: if date == chosen && count > 1 { "date chosen" } else { "date" },
                            "aria-label": "{words::day(date)}",
                            "aria-current": if date == today { "date" },
                            onclick: move |_| shared.show_day(date, View::Day),
                            "{date.format(\"%a %-d\")}"
                        }
                    }
                }
                div { class: "whole", role: "group", "aria-label": "All day",
                    span { "All day" }
                    ul {
                        for shown in whole {
                            WholeDays { key: "{crate::written(&shown)}", shown, first, count }
                        }
                    }
                }
                }
                div { class: "hours",
                    div { class: "clocks", "aria-hidden": "true",
                        for clock in clocks {
                            ol { key: "{clock.name()}", class: "clock",
                                for hour in 0..24 {
                                    li {
                                        key: "{hour}",
                                        onmounted: move |event| async move {
                                            // The morning is at the top when the page opens.
                                            if hour == 7 {
                                                let _ = event.scroll_to(ScrollBehavior::Instant).await;
                                            }
                                        },
                                        if hour > 0 { "{hour_there(first, hour, zone, clock)}" }
                                    }
                                }
                            }
                        }
                    }
                    for date in days {
                        DayHours { key: "{date}", date, events: events.clone() }
                    }
                }
            }
        }
    }
}

#[component]
fn WholeDays(shown: Shown, first: NaiveDate, count: usize) -> Element {
    let zone = Shared::use_it().zone();
    let (from, width) = columns(&shown, first, count, zone);
    rsx! {
        li { style: "grid-column: {from + 1} / span {width}",
            EventButton { shown: shown.clone(), zone, "{words::title(&shown.entry.event)}, {shown.calendar.name}" }
        }
    }
}

/// What a clock elsewhere shows at a full hour here.
fn hour_there(day: NaiveDate, hour: u32, here: Tz, there: Tz) -> String {
    if here == there {
        return format!("{hour:02}:00");
    }
    let clock = day.and_hms_opt(hour, 0, 0).unwrap_or_default();
    let shown = Moment::Time(clock, here).seen_in(there);
    shown.format("%H:%M").to_string()
}

#[component]
fn DayHours(date: NaiveDate, events: Vec<Shown>) -> Element {
    let zone = Shared::use_it().zone();
    let placed = place(&events, date, zone);
    #[expect(clippy::cast_precision_loss, reason = "a day has few minutes")]
    let rem = |minutes: i64| minutes as f64 / 60.0 * HOUR;
    #[expect(clippy::cast_precision_loss, reason = "few events are at once")]
    let share = |lane: usize, lanes: usize| lane as f64 * 100.0 / lanes as f64;
    let shared = Shared::use_it();
    rsx! {
        div { class: "hour-events",
            // The mouse's short way to "New event".
            div { class: "slots", "aria-hidden": "true",
                for half in 0..48u32 {
                    div {
                        key: "{half}",
                        onclick: move |_| {
                            if let Some(start) = date.and_hms_opt(half / 2, half % 2 * 30, 0) {
                                shared.new_event_at(start);
                            }
                        },
                    }
                }
            }
            if date == shared.today() {
                Now {}
            }
            ul { "aria-label": "{words::day(date)}",
                for one in placed {
                    li {
                        key: "{crate::written(&events[one.index])}",
                        style: "top: {rem(one.top)}rem; height: {rem(one.height)}rem; left: {share(one.lane, one.lanes)}%; width: {share(1, one.lanes)}%",
                        EventButton { shown: events[one.index].clone(), zone,
                            strong { "{words::title(&events[one.index].entry.event)}" }
                            // A shorter one has room for its title alone.
                            if one.height >= 45 {
                                span { "{hours(&events[one.index], zone)}" }
                                span { "{events[one.index].calendar.name}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The line that shows how far today has come.
#[component]
fn Now() -> Element {
    const TICK: std::time::Duration = std::time::Duration::from_secs(30);
    let zone = Shared::use_it().zone();
    let mut ticks = use_signal(|| 0_u64);
    use_future(move || async move {
        loop {
            tokio::time::sleep(TICK).await;
            ticks += 1;
        }
    });
    ticks.read();
    let now = Utc::now().with_timezone(&zone);
    let top = f64::from(now.hour() * 60 + now.minute()) / 60.0 * HOUR;
    rsx! {
        div { class: "now", "aria-hidden": "true", style: "top: {top}rem" }
    }
}

/// An event's hours, such as "18:00 to 20:00".
fn hours(shown: &Shown, zone: Tz) -> String {
    let event = &shown.entry.event;
    let clock = |moment: crate::Moment| words::clock(moment.seen_in(zone));
    format!("{} to {}", clock(event.start), clock(event.end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::day;

    #[test]
    fn weeks_are_counted_as_iso_8601_does() {
        assert_eq!(week_number(day("2026-12-28")), 53);
        assert_eq!(week_number(day("2027-01-04")), 1);
        // A week that starts on Sunday has the number of its Thursday.
        assert_eq!(week_number(day("2027-01-03")), 1);
    }

    #[test]
    fn the_list_of_zones_has_what_people_use() {
        let names: Vec<&str> = zones().map(Tz::name).collect();
        for name in ["Europe/Oslo", "Asia/Tokyo", "America/New_York", "UTC"] {
            assert!(names.contains(&name), "{name}");
        }
        assert!(!names.contains(&"Etc/GMT+5"));
    }
}
