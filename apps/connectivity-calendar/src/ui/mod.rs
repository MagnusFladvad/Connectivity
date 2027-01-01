//! Calendar's window. What every window does is in [`app_ui::window`].

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]
#![allow(
    clippy::large_types_passed_by_value,
    reason = "`Shared` is a handful of handles, and handlers need their own"
)]

mod answers;
mod detail;
mod dialogs;
mod edit;
mod grid;
mod keys;
#[cfg(test)]
mod layout;
mod lists;
mod manage;
mod place_in_day;
mod send;

use std::ops::{Deref, DerefMut};
use std::time::Duration;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Check, Frame, Icon, Look, Search, SideAccount, SideEntry, letters};
use app_ui::window::{
    AccountsHeading, Missing, NoAccounts, OpenConnectivity, Shows, WentWrong, Window, signal,
};
use app_ui::{Platform, Program, use_platform};
use calendar_data::Tz;
use chrono::{NaiveDate, NaiveDateTime, Timelike, Utc};
use dioxus::prelude::*;

use self::dialogs::{Dialogs, Question};
use self::edit::{EditPage, Editing};
use self::grid::CalendarPage;
use self::lists::{Invitations, Results};
use self::manage::SettingsPage;
use crate::{
    Backend, Calendar, CalendarChange, Draft, Hub, Problem, Settings, Shown, Together, View,
    notices, words,
};

/// How long the count of invitations waits for what the page shows.
const COUNT_AFTER: Duration = Duration::from_secs(3);
/// How often alerts are looked at.
const TICK: Duration = Duration::from_secs(20);

/// The app, for a window or a browser.
#[must_use]
pub fn program(backend: Backend) -> Program {
    Program::new("Calendar", crate::APP_ID, Root).with(backend)
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq)]
enum Page {
    /// The calendar itself.
    Calendar,
    Invitations,
    Search(String),
    Edit(Box<Editing>),
    Settings,
}

impl Page {
    /// Its name for the frame. A search stays one page while the user types.
    fn place(&self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Invitations => "invitations",
            Self::Search(_) => "search",
            Self::Edit(_) => "edit",
            Self::Settings => "settings",
        }
    }
}

/// The calendars of all accounts.
type Calendars = Together<(AccountInfo, Calendar)>;

/// What Calendar's window shows.
struct CalendarWindow;

impl Shows for CalendarWindow {
    type Hub = Hub;
    type Page = Page;
    type Question = Question;

    fn is_passing(page: &Page) -> bool {
        matches!(page, Page::Search(_) | Page::Edit(_))
    }
}

/// What every part of the window shares: what every app has ([`Window`]), and
/// Calendar's own.
#[derive(Clone, Copy)]
struct Shared {
    window: Window<CalendarWindow>,
    calendars: Signal<Calendars>,
    /// The accounts were asked for their calendars, so that none means none.
    asked: Signal<bool>,
    settings: Signal<Settings>,
    view: Signal<View>,
    /// The day the view is around, where new events go.
    day: Signal<NaiveDate>,
    /// The event the user picked.
    picked: Signal<Option<Shown>>,
    /// The form's event is on its way.
    saving: Signal<bool>,
    /// How many invitations wait for an answer.
    waiting: Signal<usize>,
}

impl Deref for Shared {
    type Target = Window<CalendarWindow>;

    fn deref(&self) -> &Self::Target {
        &self.window
    }
}

impl DerefMut for Shared {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.window
    }
}

impl Shared {
    fn new() -> Self {
        let settings = Settings::read(&crate::data_folder());
        let today = Utc::now().with_timezone(&settings.zone()).date_naive();
        Self {
            window: Window::new(Page::Calendar),
            calendars: signal(Together::default()),
            asked: signal(false),
            view: signal(settings.opens_in),
            settings: signal(settings),
            day: signal(today),
            picked: signal(None),
            saving: signal(false),
            waiting: signal(0),
        }
    }

    fn use_it() -> Self {
        use_context()
    }

    /// The time zone everything is shown in.
    fn zone(self) -> Tz {
        self.settings.read().zone()
    }

    fn today(self) -> NaiveDate {
        Utc::now().with_timezone(&self.zone()).date_naive()
    }

    /// Shows another page, without the event that was picked on this one.
    fn go(mut self, page: Page) {
        if *self.page.peek() != page {
            self.picked.set(None);
        }
        self.window.go(page);
    }

    fn back(self) {
        let before = self.before.peek().clone();
        self.go(before);
    }

    /// Shows a day in the calendar.
    fn show_day(mut self, day: NaiveDate, view: View) {
        self.go(Page::Calendar);
        self.picked.set(None);
        self.day.set(day);
        self.view.set(view);
    }

    /// Shows the next days, or those before.
    fn turn(mut self, forward: bool) {
        self.picked.set(None);
        let day = self.view.peek().turn(*self.day.peek(), forward);
        self.day.set(day);
    }

    /// Opens the form for a new event on the day that is shown.
    fn new_event(self) {
        let day = *self.day.peek();
        let zone = self.zone();
        let now = Utc::now().with_timezone(&zone).naive_local();
        // The next whole hour today, or the morning of another day.
        let hour = if day == now.date() {
            (now.hour() + 1).min(23)
        } else {
            9
        };
        self.new_event_at(day.and_hms_opt(hour, 0, 0).unwrap_or(now));
    }

    /// Opens the form for a new event that starts then.
    fn new_event_at(self, start: NaiveDateTime) {
        let zone = self.zone();
        let Some(hub) = self.hub.peek().clone() else {
            return;
        };
        let mut problem = self.problem;
        problem.set(None);
        dioxus::core::spawn_forever(async move {
            let opened = async {
                let (account, calendar) = hub.find_calendar(None).await?;
                let service = hub.service(&account.id).await?;
                let minutes = service.usual(&calendar.id).await?.minutes;
                Ok::<_, Problem>(Editing::new(
                    account.id,
                    calendar.id,
                    Draft::new(start, minutes, zone),
                ))
            };
            match opened.await {
                Ok(editing) => self.go(Page::Edit(Box::new(editing))),
                Err(Problem::NoCalendar) => self.ask(Question::FirstCalendar),
                Err(why) => problem.set(Some(why.to_string())),
            }
        });
    }
}

/// Shows alerts as they become due.
async fn follow_alerts(shared: Shared) {
    let mut from = Utc::now();
    loop {
        tokio::time::sleep(TICK).await;
        let Some(hub) = shared.hub.peek().clone() else {
            continue;
        };
        let to = Utc::now();
        // After sleep, only what still matters.
        let start = from.max(to - chrono::Duration::hours(1));
        for (title, text) in notices::since(&hub, start, to).await {
            app_ui::notice::show("Connectivity Calendar", crate::APP_ID, &title, &text).await;
        }
        from = to;
    }
}

#[component]
fn Root() -> Element {
    let mut shared = use_context_provider(Shared::new);
    let backend = use_context::<Backend>();
    let platform = use_platform();
    shared.window.use_it(&backend);
    use_future(move || keys::follow(shared));
    use_future(move || async move {
        // A browser may be far from the computer that this runs on.
        if platform == Platform::Desktop {
            follow_alerts(shared).await;
        }
    });
    let calendars = shared.use_loaded(move |hub| async move { hub.calendars(None).await });
    use_effect(move || {
        if let Some(Ok(found)) = &*calendars.read() {
            if *shared.calendars.peek() != *found {
                shared.calendars.set(found.clone());
            }
            if !*shared.asked.peek() {
                shared.asked.set(true);
            }
        }
    });
    let invitations = shared.use_loaded(move |hub| {
        let (today, zone) = (shared.today(), shared.zone());
        async move {
            // Counting reads half a year of events. What the user looks at is
            // read first.
            tokio::time::sleep(COUNT_AFTER).await;
            hub.invitations(today, zone).await
        }
    });
    use_effect(move || {
        if let Some(Ok(answer)) = &*invitations.read() {
            shared.waiting.set(answer.found.len());
        }
    });
    let page = (shared.page)();
    let question = (shared.question)().map(|question| rsx! { Dialogs { question } });
    let wanted = match &page {
        Page::Search(text) => text.clone(),
        _ => String::new(),
    };
    rsx! {
        style { {include_str!("calendar.css")} }
        Frame {
            title: "Calendar",
            icon: Icon::Calendar,
            search: rsx! {
                Search {
                    label: "Search events",
                    value: wanted,
                    oninput: move |text: String| {
                        if text.is_empty() {
                            shared.back();
                        } else {
                            shared.go(Page::Search(text));
                        }
                    },
                }
            },
            actions: rsx! { Actions {} },
            side: rsx! { Side {} },
            place: page.place(),
            dialog: question,
            said: (shared.said)(),
            WentWrong { problem: shared.problem }
            PageShown { page }
        }
    }
}

/// Accounts and calendars that couldn't answer, above what the others did.
#[component]
fn Failed(failed: Vec<(String, Problem)>) -> Element {
    let shared = Shared::use_it();
    let failed: Vec<(String, String)> = failed
        .into_iter()
        .map(|(name, problem)| (name, problem.to_string()))
        .collect();
    rsx! {
        Missing { failed, onretry: move |()| shared.refresh() }
    }
}

/// The page itself.
#[component]
fn PageShown(page: Page) -> Element {
    let shared = Shared::use_it();
    if shared.hub.read().is_none() {
        return rsx! {
            div { class: "page", role: "status", p { "Starting…" } }
        };
    }
    if shared.accounts.read().is_empty() {
        return rsx! {
            NoAccounts { app: "Calendar", problem: shared.problem }
        };
    }
    match page {
        Page::Calendar => rsx! { CalendarPage {} },
        Page::Invitations => rsx! { Invitations {} },
        // Typing goes on in the same page.
        Page::Search(text) => rsx! { Results { text } },
        Page::Edit(editing) => rsx! { EditPage { key: "{editing.key}", editing: *editing } },
        Page::Settings => rsx! { SettingsPage {} },
    }
}

/// The buttons of the top bar.
#[component]
fn Actions() -> Element {
    let shared = Shared::use_it();
    let usable = !shared.accounts.read().is_empty();
    rsx! {
        if usable {
            Button {
                label: "New event",
                look: Look::Primary,
                icon: Icon::Add,
                onclick: move |()| shared.new_event(),
            }
        }
        Button {
            label: "Settings",
            icon: Icon::Settings,
            current: (shared.page)() == Page::Settings,
            onclick: move |()| shared.go(Page::Settings),
        }
    }
}

/// Shows or hides a calendar, for the account and so on every device.
fn show_calendar(shared: Shared, account: &AccountId, calendar: &Calendar, shown: bool) {
    let (account, id) = (account.clone(), calendar.id.clone());
    let said = if shown { "shown" } else { "hidden" };
    let done = format!("{} is {said}.", calendar.name);
    shared.act(&done, move |hub| async move {
        let change = CalendarChange {
            shown: Some(shown),
            ..CalendarChange::default()
        };
        let service = hub.service(&account).await?;
        service.change_calendar(&id, &change).await
    });
}

/// Folds an account away, or unfolds it, also for the next time.
fn fold(shared: Shared, account: &str) {
    shared.set(|settings| {
        let before = settings.folded.len();
        settings.folded.retain(|one| one != account);
        if settings.folded.len() == before {
            settings.folded.push(account.to_owned());
        }
    });
}

/// The entries at the side.
#[component]
fn Side() -> Element {
    let shared = Shared::use_it();
    let page = (shared.page)();
    let accounts = shared.accounts.read().clone();
    let calendars = shared.calendars.read().found.clone();
    let folded = shared.settings.read().folded.clone();
    let names: Vec<&str> = accounts.iter().map(|account| &*account.name).collect();
    let marks = letters(&names);
    rsx! {
        ul {
            SideEntry {
                label: "Calendar",
                icon: Icon::Calendar,
                current: page == Page::Calendar,
                onclick: move |()| shared.go(Page::Calendar),
            }
            SideEntry {
                label: "Invitations",
                icon: Icon::Mail,
                current: page == Page::Invitations,
                count: Some((shared.waiting)()).filter(|waiting| *waiting > 0),
                onclick: move |()| shared.go(Page::Invitations),
            }
        }
        AccountsHeading { problem: shared.problem }
        for (account , mark) in accounts.into_iter().zip(marks) {
            SideAccount {
                key: "{account.id}",
                name: account.name.clone(),
                mark,
                service: words::service(&account),
                open: !folded.contains(&account.id.0),
                ontoggle: {
                    let id = account.id.0.clone();
                    move |()| fold(shared, &id)
                },
                badge: (account.state != State::Active).then(|| "Stopped".to_owned()),
                if has_none(shared, &account) {
                    div { class: "calendar none",
                        span { class: "quiet", "No calendar yet" }
                        Button {
                            label: "New calendar",
                            about: "in {account.name}",
                            onclick: {
                                let account = account.clone();
                                move |()| shared.ask(Question::NewCalendar(Some(account.clone())))
                            },
                        }
                    }
                }
                for (_ , calendar) in calendars.iter().filter(|(of, _)| of.id == account.id).cloned() {
                    CalendarCheck { key: "{calendar.id.0}", account: account.id.clone(), calendar }
                }
            }
        }
        OpenConnectivity { problem: shared.problem }
    }
}

/// Whether an account answered, and has no calendar at all.
fn has_none(shared: Shared, account: &AccountInfo) -> bool {
    let calendars = shared.calendars.read();
    let has_one = calendars.found.iter().any(|(of, _)| of.id == account.id);
    let failed = calendars
        .failed
        .iter()
        .any(|(name, _)| *name == account.title());
    // One that isn't in combined views wasn't asked.
    (shared.asked)() && account.in_combined && !has_one && !failed
}

/// A calendar at the side, with its color.
#[component]
fn CalendarCheck(account: AccountId, calendar: Calendar) -> Element {
    let shared = Shared::use_it();
    rsx! {
        div { class: "calendar",
            Check {
                label: calendar.name.clone(),
                checked: calendar.shown,
                onchange: {
                    let calendar = calendar.clone();
                    move |shown| show_calendar(shared, &account, &calendar, shown)
                },
            }
            Swatch { color: calendar.color.clone() }
        }
    }
}

/// A calendar's color. Its name is always beside it.
#[component]
fn Swatch(color: String) -> Element {
    // Only a real color gets into the style: others may have chosen it.
    let color = safe_color(&color);
    rsx! {
        span { class: "swatch", "aria-hidden": "true", style: "background: {color}" }
    }
}

/// A color such as `#8080FF`, or gray.
fn safe_color(color: &str) -> &str {
    let digits = color.strip_prefix('#').unwrap_or_default();
    let is_color = digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit());
    if is_color { color } else { "#737a83" }
}

#[cfg(test)]
mod tests {
    use super::safe_color;

    #[test]
    fn only_colors_get_into_the_style() {
        assert_eq!(safe_color("#8080FF"), "#8080FF");
        for bad in ["", "red", "#80", "#8080F;", "url(https://example.org)"] {
            assert_eq!(safe_color(bad), "#737a83");
        }
    }
}
