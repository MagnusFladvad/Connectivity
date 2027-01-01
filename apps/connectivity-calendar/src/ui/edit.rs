//! The form for a new event, or to change one.

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Check, Choice, Icon, Line, Look, TextField};
use calendar_data::{Alert, By, Scope, Told, Tz};
use chrono::{Datelike, NaiveDate};
use dioxus::prelude::*;

use super::dialogs::Question;
use super::grid::zones;
use super::load::use_loaded;
use super::stand_ins::{Section, TitleBar};
use super::{Page, Shared};
use crate::draft::WEEK;
use crate::{
    Calendar, CalendarId, Draft, Ending, Event, Monthly, Problem, Rhythm, Shown, Usual,
    is_repeating, words,
};

/// What the form was opened for.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Editing {
    /// Tells one opening of the form from the next.
    pub key: u64,
    pub account: AccountId,
    pub calendar: CalendarId,
    pub draft: Draft,
    /// The event as it was shown, if it is to change.
    pub original: Option<Shown>,
}

impl Editing {
    /// A new event for a calendar.
    pub fn new(account: AccountId, calendar: CalendarId, draft: Draft) -> Self {
        static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            key: OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            account,
            calendar,
            draft,
            original: None,
        }
    }

    /// An event to change.
    pub fn of(shown: &Shown, zone: Tz) -> Self {
        Self {
            original: Some(shown.clone()),
            ..Self::new(
                shown.account.id.clone(),
                shown.calendar.id.clone(),
                Draft::of(&shown.entry.event, zone),
            )
        }
    }
}

/// The calendars that take events.
pub(super) fn writable(shared: Shared) -> Vec<(AccountInfo, Calendar)> {
    let calendars = shared.calendars.read().found.clone().into_iter();
    calendars.filter(|(_, one)| one.takes_events()).collect()
}

/// A calendar's value in a choice.
pub(super) fn value_of(account: &AccountId, calendar: &CalendarId) -> String {
    format!("{account}/{}", calendar.0)
}

/// The choices of [`writable`].
pub(super) fn calendar_options(calendars: &[(AccountInfo, Calendar)]) -> Vec<(String, String)> {
    let options = calendars.iter().map(|(account, calendar)| {
        (
            value_of(&account.id, &calendar.id),
            words::calendar_in(calendar, account),
        )
    });
    options.collect()
}

impl Shared {
    /// Opens the form with an event once more: in its calendar, or in another
    /// one if that takes none.
    pub(super) fn duplicate(self, shown: &Shown, draft: Draft) {
        let calendars = writable(self);
        let same = calendars
            .iter()
            .find(|(_, one)| one.id == shown.calendar.id);
        let default = calendars.iter().find(|(_, one)| one.is_default);
        if let Some((account, calendar)) = same.or(default).or(calendars.first()) {
            let editing = Editing::new(account.id.clone(), calendar.id.clone(), draft);
            self.go(Page::Edit(Box::new(editing)));
        } else {
            self.ask(Question::FirstCalendar);
        }
    }

    /// Stores an event from the form. If people get an email about it, the user
    /// sees first who.
    pub(super) fn tell_and_save(self, editing: &Editing, event: Event, scope: Scope) {
        let before = editing.original.as_ref().map(|one| &one.entry.event);
        if Told::of(before, Some(&event)).is_empty() {
            self.save(editing, event, scope);
        } else {
            self.ask(Question::Tell(Box::new((editing.clone(), event, scope))));
        }
    }

    /// Stores an event from the form, and shows it in the calendar. If that
    /// fails, the form stays as it is.
    pub(super) fn save(mut self, editing: &Editing, event: Event, scope: Scope) {
        let Some(hub) = self.hub.peek().clone() else {
            return;
        };
        if *self.saving.peek() {
            return;
        }
        self.saving.set(true);
        self.problem.set(None);
        let editing = editing.clone();
        let day = event.start.seen_in(self.zone()).date();
        dioxus::core::spawn_forever(async move {
            let stored = async {
                let service = hub.service(&editing.account).await?;
                match &editing.original {
                    None => service.create(&editing.calendar, event).await,
                    Some(shown) => {
                        let start = shown.entry.event.start;
                        let id = &shown.entry.id;
                        service
                            .change(&editing.calendar, id, start, event, scope)
                            .await
                    }
                }
            };
            match stored.await {
                Ok(_) => {
                    self.go(Page::Calendar);
                    self.day.set(day);
                    self.say("The event is saved.");
                }
                Err(problem) => self.problem.set(Some(problem.to_string())),
            }
            self.saving.set(false);
            self.refresh();
        });
    }
}

/// A time zone, of all there are.
#[component]
pub(super) fn ZoneChoice(
    label: String,
    chosen: String,
    #[props(default)] first: Option<(String, String)>,
    onchange: EventHandler<String>,
) -> Element {
    let mut options: Vec<(String, String)> = first.into_iter().collect();
    options.extend(zones().map(|zone| (zone.name().to_owned(), zone.name().to_owned())));
    if !options.iter().any(|(name, _)| *name == chosen) {
        options.insert(0, (chosen.clone(), chosen.clone()));
    }
    rsx! {
        Choice { label, options, chosen, onchange: move |name| onchange.call(name) }
    }
}

#[component]
pub(super) fn EditPage(editing: Editing) -> Element {
    let shared = Shared::use_it();
    let is_new = editing.original.is_none();
    let is_single = editing
        .original
        .as_ref()
        .is_some_and(|one| one.entry.event.replaces.is_some());
    let mut draft = use_signal(|| editing.draft.clone());
    let mut target = use_signal(|| (editing.account.clone(), editing.calendar.clone()));
    let mut wrong = use_signal(|| None::<String>);
    // An address that was typed, but not added yet.
    let address = use_signal(String::new);
    let calendars = writable(shared);
    let usual = use_loaded(move |hub| {
        let (account, calendar) = target();
        async move { hub.service(&account).await?.usual(&calendar).await }
    });
    let usual = match &*usual.read() {
        Some(Ok(usual)) => Some(usual.clone()),
        _ => None,
    };
    // Apart from what is usual, which the service is asked for: the colors are
    // known at once.
    let colors = use_loaded(move |hub| {
        let (account, _) = target();
        async move { Ok(hub.service(&account).await?.colors()) }
    });
    let colors = match &*colors.read() {
        Some(Ok(colors)) => *colors,
        _ => &[][..],
    };
    let save = {
        let editing = editing.clone();
        move |()| match with_address(draft, address) {
            Err(problem) => wrong.set(Some(problem.to_string())),
            Ok(event) => {
                wrong.set(None);
                let (account, calendar) = target.peek().clone();
                let editing = Editing {
                    account,
                    calendar,
                    ..editing.clone()
                };
                if editing.original.as_ref().is_some_and(is_repeating) {
                    shared.ask(Question::Scope(Box::new((editing, event))));
                } else {
                    shared.tell_and_save(&editing, event, Scope::All);
                }
            }
        }
    };
    let now = draft();
    let (account, calendar) = target();
    let named = calendars.iter().find(|(_, one)| one.id == calendar);
    let named = named.map(|(account, one)| words::calendar_in(one, account));
    let accounts = shared.accounts.read();
    let in_account = accounts.iter().find(|one| one.id == account);
    let in_account = in_account.map(AccountInfo::title).unwrap_or_default();
    let mut color_options = vec![(String::new(), "Same as calendar".to_owned())];
    color_options.extend(
        colors
            .iter()
            .map(|(name, value)| ((*value).to_owned(), (*name).to_owned())),
    );
    rsx! {
        TitleBar { title: if is_new { "New event" } else { "Edit event" },
            span { class: "push" }
            Button { label: "Cancel", onclick: move |()| shared.go(Page::Calendar) }
            Button {
                label: if (shared.saving)() { "Saving…" } else { "Save" },
                look: Look::Primary,
                disabled: (shared.saving)(),
                onclick: save,
            }
        }
        if let Some(wrong) = wrong() {
            p { role: "alert", class: "warning", "{wrong}" }
        }
        div { class: "editing",
            div { class: "fields",
                TextField {
                    label: "Title",
                    value: now.title.clone(),
                    focus: true,
                    oninput: move |text| draft.write().title = text,
                }
                if is_new {
                    Choice {
                        label: "Calendar",
                        options: calendar_options(&calendars),
                        chosen: value_of(&account, &calendar),
                        onchange: move |value: String| {
                            let chosen = calendars.iter().find(|(of, one)| value_of(&of.id, &one.id) == value);
                            if let Some((of, one)) = chosen {
                                target.set((of.id.clone(), one.id.clone()));
                            }
                        },
                    }
                    // The choice may be too narrow for all of it.
                    p { class: "quiet", "In {in_account}" }
                } else {
                    Line { label: "Calendar", value: named }
                }
                Check {
                    label: "All day",
                    checked: now.all_day,
                    onchange: move |on| {
                        let mut draft = draft.write();
                        draft.all_day = on;
                        // Alerts of whole days are at other times.
                        draft.alerts = None;
                    },
                }
                Times { draft }
                if !now.all_day {
                    ZoneChoice {
                        label: "Time zone of the event",
                        chosen: now.zone.clone(),
                        onchange: move |zone| draft.write().zone = zone,
                    }
                }
                TextField {
                    label: "Where",
                    value: now.place.clone(),
                    oninput: move |text| draft.write().place = text,
                }
                Choice {
                    label: "Color",
                    options: color_options,
                    chosen: now.color.clone().unwrap_or_default(),
                    onchange: move |color: String| draft.write().color = Some(color).filter(|color| !color.is_empty()),
                }
                div { class: "field",
                    label { r#for: "event-note", "Note" }
                    textarea {
                        class: "input",
                        id: "event-note",
                        value: "{now.note}",
                        oninput: move |event| draft.write().note = event.value(),
                    }
                }
            }
            div { class: "rest",
                if is_single {
                    Section { title: "Repeat",
                        div { class: "fields",
                            p { class: "quiet", "This one of a series was changed by itself. To change how the series repeats, edit another one of it." }
                        }
                    }
                } else {
                    Repeat { draft }
                }
                Alerts { draft, usual }
                People { draft, address }
            }
        }
    }
}

/// The event of the form, with the address that may still be in its field.
fn with_address(mut draft: Signal<Draft>, mut address: Signal<String>) -> Result<Event, Problem> {
    let typed = address.peek().trim().to_owned();
    if !typed.is_empty() {
        draft.write().invite(&typed)?;
        address.set(String::new());
    }
    draft.peek().event()
}

/// Who is invited.
#[component]
fn People(draft: Signal<Draft>, address: Signal<String>) -> Element {
    let (mut draft, mut address) = (draft, address);
    let mut wrong = use_signal(|| None::<String>);
    let people = draft().people;
    let mut add = move || {
        let added = draft.write().invite(&address.peek());
        match added {
            Ok(()) => {
                address.set(String::new());
                wrong.set(None);
            }
            Err(problem) => wrong.set(Some(problem.to_string())),
        }
    };
    rsx! {
        Section { title: "People",
            div { class: "fields",
                for person in people {
                    div { key: "{person.email}", class: "person",
                        span {
                            "{person.email}"
                            br {}
                            span { class: "quiet", "{words::answer(person.answer)}" }
                        }
                        Button {
                            label: "Remove {person.email}",
                            look: Look::Bare,
                            icon: Icon::Close,
                            icon_only: true,
                            onclick: move |()| {
                                draft.write().people.retain(|one| one.email != person.email);
                            },
                        }
                    }
                }
                TextField {
                    label: "Email address",
                    kind: "email",
                    value: address(),
                    error: wrong(),
                    oninput: move |text| {
                        address.set(text);
                        wrong.set(None);
                    },
                    onenter: move |()| add(),
                }
                div { class: "buttons",
                    Button { label: "Add person", icon: Icon::Add, onclick: move |()| add() }
                }
                p { class: "quiet", "They get an invitation by email when you save." }
            }
        }
    }
}

/// When it starts and ends.
#[component]
fn Times(draft: Signal<Draft>) -> Element {
    let mut draft = draft;
    let now = draft();
    let class = if now.all_day { "" } else { "pair" };
    rsx! {
        div { class,
            TextField {
                label: "Starts",
                kind: "date",
                value: now.start_day.clone(),
                oninput: {
                    let time = now.start_time.clone();
                    move |day: String| draft.write().set_start(&day, &time)
                },
            }
            if !now.all_day {
                TextField {
                    label: "Start time",
                    kind: "time",
                    value: now.start_time.clone(),
                    oninput: {
                        let day = now.start_day.clone();
                        move |time: String| draft.write().set_start(&day, &time)
                    },
                }
            }
        }
        div { class,
            TextField {
                label: if now.all_day { "Last day" } else { "Ends" },
                kind: "date",
                value: now.end_day.clone(),
                oninput: move |day| draft.write().end_day = day,
            }
            if !now.all_day {
                TextField {
                    label: "End time",
                    kind: "time",
                    value: now.end_time.clone(),
                    oninput: move |time| draft.write().end_time = time,
                }
            }
        }
    }
}

fn option(value: &str, words: impl Into<String>) -> (String, String) {
    (value.to_owned(), words.into())
}

/// The days of a month that an event on `day` can follow.
fn monthly_options(day: NaiveDate) -> Vec<(String, String)> {
    let name = words::weekday(day.weekday());
    let nth = i64::from(day.day0() / 7 + 1);
    let mut options = vec![option("date", format!("Day {}", day.day()))];
    if nth < 5 {
        options.push(option(
            "weekday",
            format!("The {} {name}", words::which(nth)),
        ));
    }
    let week = chrono::Duration::days(7);
    if (day + week).month() != day.month() {
        options.push(option("last", format!("The last {name}")));
    }
    options
}

/// How it repeats.
#[component]
fn Repeat(draft: Signal<Draft>) -> Element {
    let mut draft = draft;
    let now = draft();
    let repeats = now.repeats.clone();
    let every = match repeats.every {
        Rhythm::Never => "never",
        Rhythm::Day => "day",
        Rhythm::Week => "week",
        Rhythm::Month => "month",
        Rhythm::Year => "year",
        Rhythm::Kept => "kept",
    };
    let mut options = vec![
        option("never", "Never"),
        option("day", "Every day"),
        option("week", "Every week"),
        option("month", "Every month"),
        option("year", "Every year"),
    ];
    if repeats.every == Rhythm::Kept {
        options.push(option("kept", "By its own rule"));
    }
    let unit = match repeats.every {
        Rhythm::Never | Rhythm::Kept => None,
        Rhythm::Day => Some("days"),
        Rhythm::Week => Some("weeks"),
        Rhythm::Month => Some("months"),
        Rhythm::Year => Some("years"),
    };
    let first = now.first_day();
    let monthly = match repeats.monthly {
        Monthly::Date => "date",
        Monthly::Weekday => "weekday",
        Monthly::LastWeekday => "last",
    };
    let ends = match repeats.ends {
        Ending::Never => "never",
        Ending::On => "on",
        Ending::After => "after",
    };
    rsx! {
        Section { title: "Repeat",
            div { class: "fields",
                Choice {
                    label: "Repeats",
                    options,
                    chosen: every,
                    onchange: move |every: String| {
                        draft.write().repeats.every = match every.as_str() {
                            "day" => Rhythm::Day,
                            "week" => Rhythm::Week,
                            "month" => Rhythm::Month,
                            "year" => Rhythm::Year,
                            "kept" => Rhythm::Kept,
                            _ => Rhythm::Never,
                        };
                    },
                }
                if let Some(unit) = unit {
                    TextField {
                        label: "Every how many {unit}",
                        kind: "number",
                        value: repeats.interval.clone(),
                        oninput: move |interval| draft.write().repeats.interval = interval,
                    }
                    if let (Rhythm::Week, Some(first)) = (repeats.every, first) {
                        fieldset { class: "weekdays",
                            legend { "On {words::weekday(first.weekday())}, and also on" }
                            for (at , day) in WEEK.into_iter().enumerate().filter(|(_, day)| *day != first.weekday()) {
                                Check {
                                    key: "{at}",
                                    label: words::weekday(day),
                                    checked: repeats.weekdays[at],
                                    onchange: move |ticked| draft.write().repeats.weekdays[at] = ticked,
                                }
                            }
                        }
                    }
                    if let (Rhythm::Month, Some(first)) = (repeats.every, first) {
                        Choice {
                            label: "On",
                            options: monthly_options(first),
                            chosen: monthly,
                            onchange: move |on: String| {
                                draft.write().repeats.monthly = match on.as_str() {
                                    "weekday" => Monthly::Weekday,
                                    "last" => Monthly::LastWeekday,
                                    _ => Monthly::Date,
                                };
                            },
                        }
                    }
                    Choice {
                        label: "Stops",
                        options: vec![option("never", "Never"), option("on", "On a day"), option("after", "After some times")],
                        chosen: ends,
                        onchange: move |ends: String| {
                            draft.write().repeats.ends = match ends.as_str() {
                                "on" => Ending::On,
                                "after" => Ending::After,
                                _ => Ending::Never,
                            };
                        },
                    }
                    if repeats.ends == Ending::On {
                        TextField {
                            label: "The last day it can repeat",
                            kind: "date",
                            value: repeats.until.clone(),
                            oninput: move |day| draft.write().repeats.until = day,
                        }
                    }
                    if repeats.ends == Ending::After {
                        TextField {
                            label: "How many times",
                            kind: "number",
                            value: repeats.times.clone(),
                            oninput: move |times| draft.write().repeats.times = times,
                        }
                    }
                }
            }
        }
    }
}

/// Usual times of alerts, in minutes before the start.
pub(super) fn alert_times(all_day: bool) -> &'static [i64] {
    const DAY: i64 = 24 * 60;
    if all_day {
        // At 9 in the morning.
        &[-540, DAY - 540, 2 * DAY - 540, 7 * DAY - 540]
    } else {
        &[0, 5, 10, 15, 30, 60, 120, DAY, 2 * DAY, 7 * DAY]
    }
}

/// When the user is told about it.
#[component]
fn Alerts(draft: Signal<Draft>, usual: Option<Usual>) -> Element {
    /// More than this, some services don't take.
    const MOST: usize = 10;
    let mut draft = draft;
    let now = draft();
    let all_day = now.all_day;
    let mut when = use_signal(|| 15_i64);
    let mut by_email = use_signal(|| false);
    let times = alert_times(all_day);
    // The choice may be of the other kind of event.
    let chosen = if times.contains(&when()) {
        when()
    } else {
        times[0]
    };
    let usual = usual.map(|usual| {
        let alerts = if all_day {
            usual.day_alerts
        } else {
            usual.alerts
        };
        words::alerts(&alerts, all_day)
    });
    let usual_words = usual.map_or_else(
        || "As usual in the calendar".to_owned(),
        |usual| format!("As usual: {usual}"),
    );
    let options = times.iter().map(|before| {
        let words = words::alert(Alert::notification(*before), all_day);
        (before.to_string(), words)
    });
    rsx! {
        Section { title: "Alerts",
            div { class: "fields",
                Choice {
                    label: "Alerts",
                    options: vec![option("usual", usual_words), option("own", "Only for this event")],
                    chosen: if now.alerts.is_some() { "own" } else { "usual" },
                    onchange: move |kind: String| {
                        draft.write().alerts = (kind == "own").then(Vec::new);
                    },
                }
                if let Some(alerts) = now.alerts.clone() {
                    if alerts.is_empty() {
                        p { class: "quiet", "No alert." }
                    }
                    for (at , alert) in alerts.iter().enumerate() {
                        Line { key: "{at}", label: words::alert(*alert, all_day),
                            Button {
                                label: "Remove alert: {words::alert(*alert, all_day)}",
                                look: Look::Bare,
                                icon: Icon::Trash,
                                icon_only: true,
                                onclick: move |()| {
                                    if let Some(alerts) = draft.write().alerts.as_mut() {
                                        alerts.remove(at);
                                    }
                                },
                            }
                        }
                    }
                    if alerts.len() < MOST {
                        Choice {
                            label: "Another alert",
                            options: options.collect::<Vec<_>>(),
                            chosen: chosen.to_string(),
                            onchange: move |before: String| when.set(before.parse().unwrap_or(0)),
                        }
                        Choice {
                            label: "Tell me by",
                            options: vec![option("notice", "Notification"), option("email", "Email")],
                            chosen: if by_email() { "email" } else { "notice" },
                            onchange: move |by: String| by_email.set(by == "email"),
                        }
                        div { class: "buttons",
                            Button {
                                label: "Add alert",
                                icon: Icon::Add,
                                onclick: move |()| {
                                    let by = if by_email() { By::Email } else { By::Notification };
                                    let alert = Alert { by, before: chosen };
                                    if let Some(alerts) = draft.write().alerts.as_mut()
                                        && !alerts.contains(&alert)
                                    {
                                        alerts.push(alert);
                                    }
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::day;

    #[test]
    fn only_days_that_a_month_can_have_are_offered() {
        let words = |text: &str| -> Vec<String> {
            let options = monthly_options(day(text)).into_iter();
            options.map(|(_, words)| words).collect()
        };
        assert_eq!(words("2027-01-14"), ["Day 14", "The second Thursday"]);
        assert_eq!(
            words("2027-01-28"),
            ["Day 28", "The fourth Thursday", "The last Thursday"]
        );
        assert_eq!(words("2027-01-31"), ["Day 31", "The last Sunday"]);
    }
}
