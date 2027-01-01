//! The questions the app asks, one at a time.

use accounts_client::{AccountId, AccountInfo, Typed};
use app_ui::parts::{Button, Check, Choice, Dialog, Look, TextField};
use calendar_data::{Role, Scope, Told};
use dioxus::prelude::*;

use super::edit::{Editing, calendar_options, value_of, writable};
use super::load::use_loaded;
use super::{Shared, send};
use crate::{Calendar, CalendarChange, Event, NewCalendar, Problem, Shown, is_repeating, words};

/// What the app asks.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Question {
    /// Which day to show.
    GoTo,
    /// Which repeats a change is for.
    Scope(Box<(Editing, Event)>),
    /// Who gets an email when this is saved.
    Tell(Box<(Editing, Event, Scope)>),
    Delete(Shown),
    /// Copy or move this somewhere.
    Send(Shown),
    /// In this account, or in one that the user picks.
    NewCalendar(Option<AccountInfo>),
    /// The same, because an event needs one.
    FirstCalendar,
    Follow(AccountInfo),
    Holidays(AccountInfo),
    EditCalendar(AccountInfo, Calendar),
    DeleteCalendar(AccountInfo, Calendar),
    Import(AccountInfo, Calendar),
}

#[component]
pub(super) fn Dialogs(question: Question) -> Element {
    match question {
        Question::GoTo => rsx! { GoTo {} },
        Question::Scope(change) => rsx! { WhichChange { editing: change.0, event: change.1 } },
        Question::Tell(change) => rsx! {
            Tell { editing: change.0, event: change.1, scope: change.2 }
        },
        Question::Delete(shown) => rsx! { Delete { shown } },
        Question::Send(shown) => rsx! { SendTo { shown } },
        Question::NewCalendar(account) => rsx! { Make { account, follows: false } },
        Question::FirstCalendar => rsx! { Make { follows: false, is_first: true } },
        Question::Follow(account) => rsx! { Make { account: Some(account), follows: true } },
        Question::Holidays(account) => rsx! { AddHolidays { account } },
        Question::EditCalendar(account, calendar) => rsx! { EditCalendar { account, calendar } },
        Question::DeleteCalendar(account, calendar) => {
            rsx! { DeleteCalendar { account, calendar } }
        }
        Question::Import(account, calendar) => rsx! { Import { account, calendar } },
    }
}

fn close(mut shared: Shared) {
    shared.question.set(None);
}

#[component]
fn GoTo() -> Element {
    let shared = Shared::use_it();
    let mut text = use_signal(|| shared.day.peek().to_string());
    let mut wrong = use_signal(|| None::<String>);
    let mut go = move || match crate::draft::read_day("Date", &text.peek()) {
        Ok(day) => {
            // Read before it is set, or the two meet.
            let view = *shared.view.peek();
            shared.show_day(day, view);
            close(shared);
        }
        Err(problem) => wrong.set(Some(problem.to_string())),
    };
    rsx! {
        Dialog {
            title: "Go to date",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Show", look: Look::Primary, onclick: move |()| go() }
            },
            TextField {
                label: "Date",
                kind: "date",
                focus: true,
                value: text(),
                error: wrong(),
                oninput: move |typed| text.set(typed),
                onenter: move |()| go(),
            }
        }
    }
}

/// The buttons for "this, later or all".
#[component]
fn Scopes(onpick: EventHandler<Scope>, danger: bool, this: bool, later: bool) -> Element {
    let shared = Shared::use_it();
    let look = if danger { Look::Danger } else { Look::Plain };
    rsx! {
        Button { label: "Cancel", onclick: move |()| close(shared) }
        if this {
            Button { label: "This event", look, onclick: move |()| onpick.call(Scope::This) }
        }
        if later {
            Button { label: "This and later", look, onclick: move |()| onpick.call(Scope::Later) }
        }
        Button { label: "All events", look, onclick: move |()| onpick.call(Scope::All) }
    }
}

#[component]
fn WhichChange(editing: Editing, event: Event) -> Element {
    let shared = Shared::use_it();
    let before = editing.original.as_ref().map(|one| &one.entry.event);
    // One event alone has no rule.
    let same_rule = before.is_some_and(|before| before.repeat == event.repeat);
    // Their calendars can't split a series.
    let with_people = !event.people.is_empty() || before.is_some_and(Event::has_people);
    rsx! {
        Dialog {
            title: "Change repeating event",
            onclose: move |()| close(shared),
            actions: rsx! {
                Scopes {
                    danger: false,
                    this: same_rule,
                    later: !with_people,
                    onpick: move |scope| {
                        close(shared);
                        shared.tell_and_save(&editing, event.clone(), scope);
                    },
                }
            },
            p { "Which events should change?" }
            if !same_rule {
                p { class: "quiet", "How it repeats can't change for one event alone." }
            }
        }
    }
}

/// Says who gets which email, before anything is sent.
#[component]
fn Tell(editing: Editing, event: Event, scope: Scope) -> Element {
    let shared = Shared::use_it();
    let before = editing.original.as_ref().map(|one| &one.entry.event);
    let told = Told::of(before, Some(&event));
    rsx! {
        Dialog {
            title: if before.is_none() { "Save and invite people" } else { "Save and tell people" },
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button {
                    label: "Save and send",
                    look: Look::Primary,
                    onclick: move |()| {
                        close(shared);
                        shared.save(&editing, event.clone(), scope);
                    },
                }
            },
            for line in words::told(&told) {
                p { "{line}" }
            }
        }
    }
}

#[component]
fn Delete(shown: Shown) -> Element {
    let mut shared = Shared::use_it();
    let title = words::title(&shown.entry.event).to_owned();
    let role = shown.entry.role;
    // An invitation goes as a whole.
    let is_guest = matches!(role, Role::Guest(_));
    let is_series = is_repeating(&shown);
    let repeats = is_series && !is_guest;
    let told = words::told_of_deletion(&shown);
    let delete = {
        let shown = shown.clone();
        move |scope| {
            close(shared);
            let shown = shown.clone();
            shared.picked.set(None);
            shared.act("Deleted.", move |hub| async move {
                let service = hub.service(&shown.account.id).await?;
                let (id, start) = (&shown.entry.id, shown.entry.event.start);
                service.delete(&shown.calendar.id, id, start, scope).await
            });
        }
    };
    let mut delete_one = delete.clone();
    rsx! {
        Dialog {
            title: if repeats { "Delete repeating event" } else { "Delete event" },
            onclose: move |()| close(shared),
            actions: rsx! {
                if repeats {
                    Scopes { danger: true, this: true, later: role == Role::Alone, onpick: delete }
                } else {
                    Button { label: "Cancel", onclick: move |()| close(shared) }
                    Button {
                        label: "Delete for good",
                        look: Look::Danger,
                        onclick: move |()| delete_one(Scope::All),
                    }
                }
            },
            p { "{title}, {words::when(&shown.entry.event, shared.zone())}" }
            if is_series && is_guest {
                p { "All dates of it are deleted." }
            }
            if let Some(told) = told {
                p { "{told}" }
            }
            p { "It can't be restored." }
        }
    }
}

#[component]
fn SendTo(shown: Shown) -> Element {
    let mut shared = Shared::use_it();
    let mut calendars = writable(shared);
    calendars
        .retain(|(account, one)| account.id != shown.account.id || one.id != shown.calendar.id);
    let first = calendars.first();
    let mut chosen = use_signal(|| {
        first
            .map(|(account, one)| value_of(&account.id, &one.id))
            .unwrap_or_default()
    });
    let event = &shown.entry.event;
    let is_whole = !is_repeating(&shown);
    // The people of an event know it as one of this account's.
    let chosen_account = calendars
        .iter()
        .find(|(account, one)| value_of(&account.id, &one.id) == chosen());
    let is_within = chosen_account.is_some_and(|(account, _)| account.id == shown.account.id);
    let can_move = shown.can_delete() && (is_within || !event.has_people());
    let options = calendar_options(&calendars);
    let mut send = {
        let shown = shown.clone();
        let calendars = calendars.clone();
        move |moves: bool| {
            let wanted = chosen.peek().clone();
            let to = calendars
                .iter()
                .find(|(account, one)| value_of(&account.id, &one.id) == wanted);
            let Some((account, calendar)) = to.cloned() else {
                return;
            };
            close(shared);
            if moves {
                shared.picked.set(None);
            }
            let shown = shown.clone();
            shared.act_and_say(move |hub| async move {
                let place = hub.place_of(&shown).await?;
                let sent = if moves {
                    hub.move_to(&place, &account.id, &calendar.id).await?
                } else {
                    hub.copy(&place, &account.id, &calendar.id).await?
                };
                let done = if moves { "moved" } else { "copied" };
                let people = if sent.without_people {
                    " Its people are not in the copy."
                } else {
                    ""
                };
                Ok(format!("The event is {done} to {}.{people}", calendar.name))
            });
        }
    };
    let mut copy = send.clone();
    rsx! {
        Dialog {
            title: "Copy or move",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                if !options.is_empty() {
                    if can_move {
                        Button { label: "Move", onclick: move |()| send(true) }
                    }
                    Button { label: "Copy", look: Look::Primary, onclick: move |()| copy(false) }
                }
            },
            if options.is_empty() {
                p { "There is no other calendar that takes events." }
            } else {
                Choice {
                    label: "To",
                    options,
                    chosen: chosen(),
                    onchange: move |value| chosen.set(value),
                }
                if !is_whole {
                    p { class: "quiet", "The whole series is copied or moved." }
                }
                if event.has_people() {
                    p { class: "quiet", "A copy is without the event's people." }
                }
            }
        }
    }
}

/// The color of a calendar.
#[component]
fn ColorChoice(
    colors: Vec<(&'static str, &'static str)>,
    chosen: String,
    onchange: EventHandler<String>,
) -> Element {
    let mut options: Vec<(String, String)> = colors
        .into_iter()
        .map(|(name, value)| (value.to_owned(), name.to_owned()))
        .collect();
    if !options.iter().any(|(value, _)| *value == chosen) {
        options.insert(0, (chosen.clone(), "As it is".to_owned()));
    }
    rsx! {
        Choice { label: "Color", options, chosen, onchange: move |color| onchange.call(color) }
    }
}

/// Makes a calendar, or follows a link. Without an account, the user picks one.
#[component]
fn Make(
    #[props(default)] account: Option<AccountInfo>,
    follows: bool,
    #[props(default)] is_first: bool,
) -> Element {
    let shared = Shared::use_it();
    let is_given = account.is_some();
    let accounts = shared.accounts.read().clone();
    let mut chosen = use_signal(|| {
        let first = account.as_ref().or(accounts.first());
        first.map_or_else(|| AccountId(String::new()), |one| one.id.clone())
    });
    let known = use_loaded(move |hub| {
        let id = chosen();
        async move {
            let service = hub.service(&id).await?;
            Ok((service.colors(), service.addresses()))
        }
    });
    let (colors, addresses) = match &*known.read() {
        Some(Ok((colors, addresses))) => (colors.to_vec(), addresses.clone()),
        _ => (Vec::new(), Vec::new()),
    };
    let mut name = use_signal(String::new);
    let mut about = use_signal(String::new);
    let mut link = use_signal(String::new);
    let mut color = use_signal(String::new);
    let mut address = use_signal(String::new);
    let mut wrong = use_signal(|| false);
    let first_color = colors.first().map(|(_, value)| (*value).to_owned());
    let color_now = Some(color())
        .filter(|color| !color.is_empty())
        .or(first_color)
        .unwrap_or_default();
    let address_now = Some(address())
        .filter(|address| !address.is_empty())
        .or(addresses.first().cloned())
        .unwrap_or_default();
    let is_ready = !color_now.is_empty();
    let addresses: Vec<(String, String)> = addresses
        .into_iter()
        .map(|address| (address.clone(), address))
        .collect();
    let make = {
        let (color, address) = (color_now.clone(), address_now.clone());
        move |()| {
            let link = link.peek().trim().to_owned();
            if name.peek().trim().is_empty() || (follows && !link.starts_with("http")) {
                wrong.set(true);
                return;
            }
            let new = NewCalendar {
                name: name.peek().trim().to_owned(),
                about: about.peek().trim().to_owned(),
                color: color.clone(),
                address: Some(address.clone()).filter(|address| !address.is_empty()),
                link: follows.then_some(link),
            };
            close(shared);
            let account = chosen.peek().clone();
            shared.act("The calendar is there.", move |hub| async move {
                let service = hub.service(&account).await?;
                service.create_calendar(&new).await.map(drop)
            });
        }
    };
    rsx! {
        Dialog {
            title: if follows { "Subscribe from a link" } else { "New calendar" },
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button {
                    label: if follows { "Subscribe" } else { "Make calendar" },
                    look: Look::Primary,
                    disabled: !is_ready,
                    onclick: make,
                }
            },
            if is_first {
                p { "An event needs a calendar. Make one first." }
            }
            if !is_given && accounts.len() > 1 {
                Choice {
                    label: "Account",
                    options: accounts.iter().map(|one| (one.id.0.clone(), one.title())).collect::<Vec<_>>(),
                    chosen: chosen().0,
                    onchange: move |id| {
                        chosen.set(AccountId(id));
                        // Another account may have other ones.
                        color.set(String::new());
                        address.set(String::new());
                    },
                }
            }
            if follows {
                TextField {
                    label: "Link",
                    kind: "url",
                    focus: true,
                    value: link(),
                    error: (wrong() && !link().trim().starts_with("http")).then(|| "Enter a link that starts with https://.".to_owned()),
                    hint: "The service gets this link and reads the calendar from it.",
                    oninput: move |text| link.set(text),
                }
            }
            TextField {
                label: "Name",
                focus: !follows,
                value: name(),
                error: (wrong() && name().trim().is_empty()).then(|| "Enter a name.".to_owned()),
                oninput: move |text| name.set(text),
            }
            if !follows {
                TextField {
                    label: "Description",
                    value: about(),
                    oninput: move |text| about.set(text),
                }
            }
            ColorChoice { colors, chosen: color_now, onchange: move |value| color.set(value) }
            if addresses.len() > 1 {
                Choice {
                    label: "Invitation address",
                    options: addresses,
                    chosen: address_now,
                    onchange: move |value| address.set(value),
                }
            }
        }
    }
}

#[component]
fn AddHolidays(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let known = use_loaded(move |hub| {
        let id = id.clone();
        async move {
            let service = hub.service(&id).await?;
            Ok((service.colors(), service.holidays().await?))
        }
    });
    let mut chosen = use_signal(String::new);
    let known = known.read();
    let options: Vec<(String, String)> = match &*known {
        Some(Ok((_, listed))) => listed
            .iter()
            .map(|one| {
                let words = format!("{}, {}", one.country, one.language);
                (one.id.0.clone(), words)
            })
            .collect(),
        _ => Vec::new(),
    };
    let color = match &*known {
        Some(Ok((colors, _))) => colors.first().map(|(_, value)| *value),
        _ => None,
    };
    let chosen_now = Some(chosen())
        .filter(|id| !id.is_empty())
        .or(options.first().map(|(id, _)| id.clone()))
        .unwrap_or_default();
    let is_ready = !options.is_empty();
    let add = {
        let id = crate::CalendarId(chosen_now.clone());
        move |()| {
            close(shared);
            let (account, id) = (account.id.clone(), id.clone());
            shared.act("The holidays are added.", move |hub| async move {
                let service = hub.service(&account).await?;
                service.add_holidays(&id, color.unwrap_or_default()).await
            });
        }
    };
    rsx! {
        Dialog {
            title: "Public holidays",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Add holidays", look: Look::Primary, disabled: !is_ready, onclick: add }
            },
            match &*known {
                None => rsx! { p { role: "status", "Loading…" } },
                Some(Err(problem)) => rsx! { p { role: "alert", "{problem}" } },
                Some(Ok(_)) => rsx! {
                    Choice {
                        label: "Country",
                        options,
                        chosen: chosen_now,
                        onchange: move |id| chosen.set(id),
                    }
                },
            }
        }
    }
}

#[component]
fn EditCalendar(account: AccountInfo, calendar: Calendar) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let colors = use_loaded(move |hub| {
        let id = id.clone();
        async move { Ok(hub.service(&id).await?.colors()) }
    });
    let colors = match &*colors.read() {
        Some(Ok(colors)) => colors.to_vec(),
        _ => Vec::new(),
    };
    let mut name = use_signal(|| calendar.name.clone());
    let mut about = use_signal(|| calendar.about.clone());
    let mut color = use_signal(|| calendar.color.clone());
    let mut wrong = use_signal(|| None::<String>);
    let save = {
        let calendar = calendar.clone();
        move |()| {
            let given = name.peek().trim().to_owned();
            if given.is_empty() {
                wrong.set(Some("Enter a name.".to_owned()));
                return;
            }
            // Only what is new is sent.
            let new = |now: String, before: &String| Some(now).filter(|now| now != before);
            let change = CalendarChange {
                name: new(given, &calendar.name),
                about: new(about.peek().trim().to_owned(), &calendar.about),
                color: new(color.peek().clone(), &calendar.color),
                shown: None,
            };
            close(shared);
            if change == CalendarChange::default() {
                return;
            }
            let (account, id) = (account.id.clone(), calendar.id.clone());
            shared.act("The calendar is changed.", move |hub| async move {
                let service = hub.service(&account).await?;
                service.change_calendar(&id, &change).await
            });
        }
    };
    rsx! {
        Dialog {
            title: "Edit calendar",
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Save calendar", look: Look::Primary, onclick: save }
            },
            TextField {
                label: "Name",
                focus: true,
                value: name(),
                error: wrong(),
                oninput: move |text| name.set(text),
            }
            TextField {
                label: "Description",
                value: about(),
                oninput: move |text| about.set(text),
            }
            ColorChoice { colors, chosen: color(), onchange: move |value| color.set(value) }
        }
    }
}

#[component]
fn DeleteCalendar(account: AccountInfo, calendar: Calendar) -> Element {
    let shared = Shared::use_it();
    let is_own = calendar.kind == crate::Kind::Own;
    let mut sure = use_signal(|| false);
    let mut password = use_signal(String::new);
    let mut wrong = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let asked = {
        let (account, id) = (account.id.clone(), calendar.id.clone());
        use_loaded(move |hub| {
            let (account, id) = (account.clone(), id.clone());
            async move { hub.service(&account).await?.needs_password(&id).await }
        })
    };
    let (needs_password, is_known, problem) = match &*asked.read() {
        Some(Ok(needs)) => (*needs, true, None),
        Some(Err(problem)) => (false, false, Some(problem.to_string())),
        None => (false, false, None),
    };
    // Typing the password says as much as ticking the box.
    let missing = if needs_password {
        password
            .read()
            .is_empty()
            .then_some("Type the password first")
    } else {
        (is_own && !sure()).then_some("Tick the box first")
    };
    let is_ready = is_known && missing.is_none() && !busy();
    let delete = {
        let (account, id) = (account.id.clone(), calendar.id.clone());
        move |()| {
            let Some(hub) = shared.hub.peek().clone().filter(|_| is_ready) else {
                return;
            };
            let typed = Typed(std::mem::take(&mut *password.write()));
            let typed = needs_password.then_some(typed);
            let (account, id) = (account.clone(), id.clone());
            busy.set(true);
            wrong.set(None);
            // The question stays open until this is done.
            spawn(async move {
                let deleted = async {
                    hub.service(&account)
                        .await?
                        .delete_calendar(&id, typed)
                        .await
                };
                match deleted.await {
                    Ok(()) => {
                        close(shared);
                        shared.say("The calendar is gone.");
                    }
                    Err(problem) => {
                        wrong.set(Some(problem.to_string()));
                        busy.set(false);
                    }
                }
                shared.refresh();
            });
        }
    };
    let leave = move |()| {
        if !busy() {
            close(shared);
        }
    };
    rsx! {
        Dialog {
            title: if is_own { "Delete calendar" } else { "Remove calendar" },
            onclose: leave,
            actions: rsx! {
                Button { label: "Cancel", disabled: busy(), onclick: leave }
                Button {
                    label: if busy() { "Deleting…" } else if is_own { "Delete for good" } else { "Remove" },
                    look: Look::Danger,
                    disabled: !is_ready,
                    hint: missing.map(str::to_owned),
                    onclick: delete.clone(),
                }
            },
            if is_own {
                p { "{words::calendar_in(&calendar, &account)}, is deleted with all its events. It can't be restored." }
            } else {
                p { "{calendar.name} disappears from {account.title()}. The calendar itself stays where it is." }
            }
            if needs_password {
                TextField {
                    label: "Password",
                    value: password(),
                    kind: "password",
                    focus: true,
                    hint: format!(
                        "{} asks for the password of {} again before this. It isn't saved.",
                        account.service.name(),
                        account.email,
                    ),
                    error: wrong(),
                    oninput: move |text| password.set(text),
                    onenter: delete,
                }
            } else {
                if is_own && is_known {
                    Check {
                        label: "Delete it with all its events",
                        checked: sure(),
                        onchange: move |ticked| sure.set(ticked),
                    }
                }
                if let Some(problem) = problem.or(wrong()) {
                    p { role: "alert", "{problem}" }
                }
            }
        }
    }
}

#[component]
fn Import(account: AccountInfo, calendar: Calendar) -> Element {
    const FILE: &str = "import-file";
    let shared = Shared::use_it();
    let mut wrong = use_signal(|| None::<String>);
    let mut left_out = use_signal(Vec::<(String, String)>::new);
    let mut result = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let import = {
        let (account, id) = (account.id.clone(), calendar.id.clone());
        move |()| {
            if busy() {
                return;
            }
            let (account, id) = (account.clone(), id.clone());
            let Some(hub) = shared.hub.peek().clone() else {
                return;
            };
            let zone = shared.settings.peek().zone();
            busy.set(true);
            wrong.set(None);
            spawn(async move {
                let imported = async {
                    let text = send::chosen_file(FILE).await?;
                    let text =
                        text.ok_or_else(|| Problem::Other("Choose a file first.".to_owned()))?;
                    hub.service(&account).await?.import(&id, &text, zone).await
                };
                match imported.await {
                    Ok(imported) => {
                        result.set(Some(words::imported(&imported)));
                        left_out.set(imported.left_out);
                    }
                    Err(problem) => wrong.set(Some(problem.to_string())),
                }
                busy.set(false);
                shared.refresh();
            });
        }
    };
    let is_done = result().is_some();
    rsx! {
        Dialog {
            title: "Import calendar file",
            onclose: move |()| close(shared),
            actions: rsx! {
                if is_done {
                    Button { label: "Done", look: Look::Primary, onclick: move |()| close(shared) }
                } else {
                    Button { label: "Cancel", onclick: move |()| close(shared) }
                    Button {
                        label: if busy() { "Importing…" } else { "Import" },
                        look: Look::Primary,
                        disabled: busy(),
                        onclick: import,
                    }
                }
            },
            if let Some(result) = result() {
                p { role: "status", "{result}" }
                ul {
                    for (title , why) in left_out() {
                        li { "{title}: {why}" }
                    }
                }
            } else {
                p { "The events go to {words::calendar_in(&calendar, &account)}." }
                div { class: "field",
                    label { r#for: FILE, "Calendar file (.ics)" }
                    input { class: "input", id: FILE, r#type: "file", accept: ".ics,text/calendar" }
                }
                if let Some(wrong) = wrong() {
                    p { role: "alert", "{wrong}" }
                }
            }
        }
    }
}
