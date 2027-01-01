//! The window, which is also the web page (docs/sketches, calendar-1 to -5).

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
mod load;
mod manage;
mod place_in_day;
mod send;
mod stand_ins;

use std::sync::Arc;
use std::time::Duration;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, App};
use app_ui::parts::{
    Announcement, Button, Card, Check, Frame, Icon, Look, Search, SideAccount, SideEntry, Weight,
};
use app_ui::{Platform, Program, use_platform};
use calendar_data::Tz;
use chrono::{NaiveDate, NaiveDateTime, Timelike, Utc};
use dioxus::prelude::*;

use self::dialogs::{Dialogs, Question};
use self::edit::{EditPage, Editing};
use self::grid::CalendarPage;
use self::lists::{Invitations, Results};
use self::load::use_loaded;
use self::manage::SettingsPage;
use crate::{
    Backend, Calendar, CalendarChange, Draft, Hub, Problem, Settings, Shown, Together, View,
    notices, words,
};

/// How often changes from elsewhere are looked for. Proton's web app does
/// it this often, and no other service was measured yet.
const LOOK: Duration = Duration::from_secs(60);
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

/// What every part of the window shares. It belongs to the whole program: an
/// action outlives the dialog that started it.
#[derive(Clone, Copy)]
struct Shared {
    hub: Signal<Option<Arc<Hub>>>,
    /// The accounts, kept current.
    accounts: Signal<Vec<AccountInfo>>,
    calendars: Signal<Calendars>,
    /// The accounts were asked for their calendars, so that none means none.
    asked: Signal<bool>,
    settings: Signal<Settings>,
    page: Signal<Page>,
    /// The page before, to go back to.
    before: Signal<Page>,
    view: Signal<View>,
    /// The day the view is around, where new events go.
    day: Signal<NaiveDate>,
    /// The event the user picked.
    picked: Signal<Option<Shown>>,
    question: Signal<Option<Question>>,
    /// The form's event is on its way.
    saving: Signal<bool>,
    /// What the user did last is on its way.
    busy: Signal<bool>,
    /// How many invitations wait for an answer.
    waiting: Signal<usize>,
    /// Counts up when something changed, so that what is shown is read again.
    changes: Signal<u64>,
    /// What went wrong last.
    problem: Signal<Option<String>>,
    /// What went well last.
    said: Signal<String>,
}

impl Shared {
    fn new() -> Self {
        fn signal<T: 'static>(value: T) -> Signal<T> {
            Signal::new_in_scope(value, ScopeId::ROOT)
        }
        let settings = Settings::read(&crate::files::data_folder());
        let today = Utc::now().with_timezone(&settings.zone()).date_naive();
        Self {
            hub: signal(None),
            accounts: signal(Vec::new()),
            calendars: signal(Together::default()),
            asked: signal(false),
            view: signal(settings.opens_in),
            settings: signal(settings),
            page: signal(Page::Calendar),
            before: signal(Page::Calendar),
            day: signal(today),
            picked: signal(None),
            question: signal(None),
            saving: signal(false),
            busy: signal(false),
            waiting: signal(0),
            changes: signal(0),
            problem: signal(None),
            said: signal(String::new()),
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

    /// Does something, then reads again what is shown. Says `done`, or what
    /// went wrong.
    fn act<F>(self, done: &str, action: impl FnOnce(Arc<Hub>) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem>> + 'static,
    {
        let done = done.to_owned();
        self.act_and_say(move |hub| {
            let action = action(hub);
            async move { action.await.map(|()| done) }
        });
    }

    /// The same, where the action knows what to say.
    fn act_and_say<F>(mut self, action: impl FnOnce(Arc<Hub>) -> F + 'static)
    where
        F: Future<Output = Result<String, Problem>> + 'static,
    {
        let Some(hub) = self.hub.peek().clone() else {
            return;
        };
        self.problem.set(None);
        self.said.set(String::new());
        self.busy.set(true);
        dioxus::core::spawn_forever(async move {
            match action(hub).await {
                Ok(done) => self.said.set(done),
                Err(problem) => self.problem.set(Some(problem.to_string())),
            }
            self.busy.set(false);
            self.refresh();
        });
    }

    fn refresh(mut self) {
        *self.changes.write() += 1;
    }

    fn go(mut self, page: Page) {
        let now = self.page.peek().clone();
        if now == page {
            return;
        }
        if !matches!(now, Page::Search(_) | Page::Edit(_)) {
            self.before.set(now);
        }
        self.picked.set(None);
        self.problem.set(None);
        self.said.set(String::new());
        self.page.set(page);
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

    fn ask(mut self, question: Question) {
        self.question.set(Some(question));
    }

    fn say(mut self, text: impl Into<String>) {
        self.said.set(text.into());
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

/// Keeps the accounts current. If the service ends, it's started again.
async fn follow_accounts(backend: Backend, mut shared: Shared) {
    loop {
        let watched = async {
            let hub = backend.hub().await?;
            let mut watcher = hub.accounts_client().watch().await?;
            shared.hub.set(Some(Arc::clone(&hub)));
            shared.problem.set(None);
            loop {
                let accounts = watcher.next().await?;
                hub.forget_gone(&accounts);
                shared.accounts.set(accounts);
                shared.refresh();
            }
        };
        let watched: Result<std::convert::Infallible, Problem> = watched.await;
        match watched {
            Ok(never) => match never {},
            Err(problem) => shared.problem.set(Some(problem.to_string())),
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// Looks for changes from elsewhere.
async fn follow_changes(shared: Shared) {
    loop {
        tokio::time::sleep(LOOK).await;
        let Some(hub) = shared.hub.peek().clone() else {
            continue;
        };
        match hub.refresh().await {
            Ok(true) => shared.refresh(),
            Ok(false) => {}
            Err(problem) => tracing::info!(%problem, "can't look for changes"),
        }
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
    use_future(move || follow_accounts(backend.clone(), shared));
    use_future(move || follow_changes(shared));
    use_future(move || keys::follow(shared));
    use_future(move || async move {
        // A browser may be far from the computer that this runs on.
        if platform == Platform::Desktop {
            follow_alerts(shared).await;
        }
    });
    let calendars = use_loaded(move |hub| async move { hub.calendars(None).await });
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
    let invitations = use_loaded(move |hub| {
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
        style { {include_str!("stand_ins.css")} }
        style { {include_str!("calendar.css")} }
        Frame {
            title: "Calendar",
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
            Announcement { text: (shared.said)() }
            if let Some(problem) = (shared.problem)() {
                ProblemCard { problem }
            }
            PageShown { page }
        }
    }
}

/// What went wrong, and what the user can do.
#[component]
fn ProblemCard(problem: String) -> Element {
    let mut shared = Shared::use_it();
    rsx! {
        div { class: "page", role: "alert",
            Card { title: "That did not work", weight: Weight::Danger,
                p { "{problem}" }
                div { class: "buttons",
                    Button { label: "Close", icon: Icon::Close, onclick: move |()| shared.problem.set(None) }
                }
            }
        }
    }
}

/// Accounts and calendars that couldn't answer, above what the others did.
#[component]
fn Failed(failed: Vec<(String, Problem)>) -> Element {
    let shared = Shared::use_it();
    if failed.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "page", role: "alert",
            Card { title: "Something is missing here", weight: Weight::Danger,
                for (name , problem) in failed {
                    p { key: "{name}", "{name}: {problem}" }
                }
                div { class: "buttons",
                    Button { label: "Try again", onclick: move |()| shared.refresh() }
                }
            }
        }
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
        return rsx! { NoAccounts {} };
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

#[component]
fn NoAccounts() -> Element {
    rsx! {
        div { class: "page",
            h2 { "Your calendars in every account" }
            Card { title: "No accounts yet", weight: Weight::Strong,
                p { "Add an account in Connectivity, and its calendars appear here. If it is there already, let Calendar use it." }
                ManageAccounts { primary: true }
            }
        }
    }
}

/// Opens Connectivity, which is on the computer Calendar runs on.
#[component]
fn ManageAccounts(#[props(default)] primary: bool) -> Element {
    let mut shared = Shared::use_it();
    if use_platform() == Platform::Web {
        return rsx! {
            p { class: "quiet", "Manage accounts in Connectivity." }
        };
    }
    rsx! {
        div { class: "buttons",
            Button {
                label: "Manage accounts",
                look: if primary { Look::Primary } else { Look::Bare },
                onclick: move |()| {
                    if let Err(error) = App::Accounts.open() {
                        shared.problem.set(Some(format!("Can't open Connectivity: {error}")));
                    }
                },
            }
        }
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
    if accounts.is_empty() {
        return rsx! {
            ManageAccounts {}
        };
    }
    rsx! {
        ul {
            SideEntry {
                label: "Calendar",
                current: page == Page::Calendar,
                onclick: move |()| shared.go(Page::Calendar),
            }
            SideEntry {
                label: "Invitations",
                current: page == Page::Invitations,
                count: Some((shared.waiting)()).filter(|waiting| *waiting > 0),
                onclick: move |()| shared.go(Page::Invitations),
            }
        }
        h2 { "Accounts" }
        for account in accounts {
            SideAccount {
                key: "{account.id}",
                name: account.name.clone(),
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
