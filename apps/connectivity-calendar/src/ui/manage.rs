//! Settings of the app, and the calendars of each account.

use accounts_client::AccountInfo;
use app_ui::parts::{Button, Card, Choice, Icon, Line, Look, Switch};
use app_ui::use_platform;
use calendar_data::Alert;
use chrono::Weekday;
use dioxus::prelude::*;

use super::dialogs::Question;
use super::edit::{ZoneChoice, alert_times};
use super::load::use_loaded;
use super::{ManageAccounts, Shared, keys, send};
use crate::{Calendar, Kind, Settings, UsualChange, View, words};

impl Shared {
    /// Changes the user's choices, and keeps them.
    pub(super) fn set(mut self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.peek().clone();
        change(&mut settings);
        if let Err(error) = settings.write(&crate::files::data_folder()) {
            self.problem
                .set(Some(format!("Can't store the settings: {error}")));
        }
        self.settings.set(settings);
    }
}

#[component]
pub(super) fn SettingsPage() -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    let calendars = shared.calendars.read().found.clone();
    // Two accounts can both have a "Personal".
    let several = accounts.len() > 1;
    let called = move |account: &AccountInfo, calendar: &Calendar| {
        if several {
            words::calendar_in(calendar, account)
        } else {
            calendar.name.clone()
        }
    };
    rsx! {
        div { class: "page",
            h2 { "Settings" }
            div { class: "cards",
                AppCard {}
                Card { title: "Accounts",
                    p { "Sign in, and choose the order of the accounts and which of them appear in views of all accounts." }
                    ManageAccounts {}
                }
            }
            for account in accounts {
                section { key: "{account.id}", class: "stack", "aria-label": "Calendars of {account.title()}",
                    div {
                        h2 { "{account.name}" }
                        p { class: "quiet", "{words::service(&account)}" }
                    }
                    div { class: "cards",
                        for (_ , calendar) in calendars.iter().filter(|(of, _)| of.id == account.id).cloned() {
                            CalendarCard {
                                key: "{calendar.id.0}",
                                called: called(&account, &calendar),
                                account: account.clone(),
                                calendar,
                            }
                        }
                        AddCard { account: account.clone() }
                    }
                }
            }
        }
    }
}

/// How the app itself shows the calendars, on this computer.
#[component]
fn AppCard() -> Element {
    let shared = Shared::use_it();
    let settings = shared.settings.read().clone();
    let views = View::ALL.map(|view| (view.name().to_owned(), view.name().to_owned()));
    let days = [Weekday::Mon, Weekday::Sat, Weekday::Sun];
    let days = days.map(|day| (day.to_string(), words::weekday(day).to_owned()));
    let local = crate::settings::local_zone();
    rsx! {
        Card { title: "In this app",
            Choice {
                label: "Opens in",
                options: views.to_vec(),
                chosen: settings.opens_in.name(),
                onchange: move |name: String| {
                    if let Some(view) = View::ALL.into_iter().find(|view| view.name() == name) {
                        shared.set(|settings| settings.opens_in = view);
                    }
                },
            }
            Choice {
                label: "Week starts on",
                options: days.to_vec(),
                chosen: settings.week_starts.to_string(),
                onchange: move |day: String| {
                    if let Ok(day) = day.parse() {
                        shared.set(|settings| settings.week_starts = day);
                    }
                },
            }
            Switch {
                label: "Week numbers",
                on: settings.week_numbers,
                onchange: move |on| shared.set(|settings| settings.week_numbers = on),
            }
            ZoneChoice {
                label: "Time zone",
                first: (String::new(), format!("This computer's ({})", local.name())),
                chosen: settings.zone.unwrap_or_default(),
                onchange: move |zone: String| {
                    shared.set(|settings| settings.zone = Some(zone).filter(|zone| !zone.is_empty()));
                },
            }
            ZoneChoice {
                label: "Second time zone",
                first: (String::new(), "None".to_owned()),
                chosen: settings.second_zone.unwrap_or_default(),
                onchange: move |zone: String| {
                    let zone = Some(zone).filter(|zone| !zone.is_empty());
                    shared.set(|settings| settings.second_zone = zone);
                },
            }
            Switch {
                label: "Keyboard shortcuts",
                hint: keys::HINT,
                on: settings.shortcuts,
                onchange: move |on| shared.set(|settings| settings.shortcuts = on),
            }
            div { class: "buttons",
                Button {
                    label: "Refresh",
                    icon: Icon::Refresh,
                    hint: "Changes from elsewhere appear within a minute by themselves.",
                    onclick: move |()| {
                        shared.act("Refreshed.", |hub| async move { hub.refresh().await.map(drop) });
                    },
                }
            }
        }
    }
}

/// What an account can get more of.
#[component]
fn AddCard(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let ask = |question: fn(AccountInfo) -> Question| {
        let account = account.clone();
        move |()| shared.ask(question(account.clone()))
    };
    let name = &account.name;
    rsx! {
        Card { title: "More for {name}",
            div { class: "buttons",
                Button { label: "New calendar", onclick: ask(|account| Question::NewCalendar(Some(account))) }
                Button { label: "Public holidays", onclick: ask(Question::Holidays) }
                Button { label: "Subscribe from a link", onclick: ask(Question::Follow) }
            }
        }
    }
}

/// A calendar and what can be done with it. Its controls name it as `called`.
#[component]
fn CalendarCard(account: AccountInfo, calendar: Calendar, called: String) -> Element {
    let shared = Shared::use_it();
    let platform = use_platform();
    let is_own = calendar.kind == Kind::Own;
    let ask = |question: fn(AccountInfo, Calendar) -> Question| {
        let (account, calendar) = (account.clone(), calendar.clone());
        move |()| shared.ask(question(account.clone(), calendar.clone()))
    };
    let export = {
        let (account, calendar) = (account.id.clone(), calendar.clone());
        move |()| {
            let (account, calendar) = (account.clone(), calendar.clone());
            let zone = shared.settings.peek().zone();
            shared.act_and_say(move |hub| async move {
                let service = hub.service(&account).await?;
                let (text, unreadable) = service.export(&calendar.id, zone).await?;
                send::save(platform, &calendar.name, &text, unreadable).await
            });
        }
    };
    let make_default = {
        let (account, id) = (account.id.clone(), calendar.id.clone());
        move |on: bool| {
            // Another one becomes it instead; none is no choice.
            if on {
                let (account, id) = (account.clone(), id.clone());
                shared.act("New events go there now.", move |hub| async move {
                    hub.service(&account).await?.set_default(&id).await
                });
            }
        }
    };
    // Its name, if the service has one for it.
    let (of, value) = (account.id.clone(), calendar.color.clone());
    let color = use_loaded(move |hub| {
        let (of, value) = (of.clone(), value.clone());
        async move {
            let colors = hub.service(&of).await?.colors();
            let known = colors.iter().find(|one| one.1.eq_ignore_ascii_case(&value));
            Ok(known.map(|(name, _)| (*name).to_owned()))
        }
    });
    let color = match &*color.read() {
        Some(Ok(Some(name))) => name.clone(),
        _ => calendar.color.clone(),
    };
    rsx! {
        Card { title: calendar.name.clone(),
            Line { label: words::kind(&calendar), value: color }
            if !calendar.about.is_empty() {
                Line { label: "Description", value: calendar.about.clone() }
            }
            if is_own {
                Line { label: "Invitation address", value: calendar.address.clone() }
            }
            if !calendar.usable {
                p { role: "note", class: "warning", "It can't be opened here. Open it in the browser to repair it." }
            }
            if calendar.writable && calendar.usable {
                Switch {
                    label: "For new events",
                    about: "in {called}",
                    on: calendar.is_default,
                    onchange: make_default,
                }
                UsualChoices { account: account.clone(), calendar: calendar.clone(), called: called.clone() }
            }
            div { class: "buttons",
                Button { label: "Edit", about: called.clone(), onclick: ask(Question::EditCalendar) }
                if calendar.writable && calendar.usable {
                    Button { label: "Import", about: "into {called}", onclick: ask(Question::Import) }
                }
                if calendar.usable {
                    Button { label: "Export", about: called.clone(), onclick: export }
                }
                Button {
                    label: if is_own { "Delete" } else { "Remove" },
                    about: called.clone(),
                    look: Look::Danger,
                    onclick: ask(Question::DeleteCalendar),
                }
            }
        }
    }
}

/// How long new events are, and their alerts.
#[component]
fn UsualChoices(account: AccountInfo, calendar: Calendar, called: String) -> Element {
    let shared = Shared::use_it();
    let (of, id) = (account.id.clone(), calendar.id.clone());
    let usual = use_loaded(move |hub| {
        let (of, id) = (of.clone(), id.clone());
        async move { hub.service(&of).await?.usual(&id).await }
    });
    let usual = match &*usual.read() {
        None => {
            return rsx! {
                p { role: "status", "Loading…" }
            };
        }
        Some(Err(problem)) => {
            return rsx! {
                p { role: "alert", "{problem}" }
            };
        }
        Some(Ok(usual)) => usual.clone(),
    };
    // Only what the user changed is sent: an earlier change may still be on its
    // way.
    let change = {
        let (account, id) = (account.id.clone(), calendar.id.clone());
        move |change: UsualChange| {
            let (account, id) = (account.clone(), id.clone());
            shared.act("Changed.", move |hub| async move {
                hub.service(&account).await?.set_usual(&id, &change).await
            });
        }
    };
    let mut lengths = vec![15, 30, 45, 60, 90, 120];
    if !lengths.contains(&usual.minutes) {
        lengths.push(usual.minutes);
        lengths.sort_unstable();
    }
    let lengths: Vec<(String, String)> = lengths
        .into_iter()
        .map(|minutes| (minutes.to_string(), format!("{minutes} minutes")))
        .collect();
    let set_length = {
        let change = change.clone();
        move |minutes: String| {
            if let Ok(minutes) = minutes.parse() {
                change(UsualChange {
                    minutes: Some(minutes),
                    ..UsualChange::default()
                });
            }
        }
    };
    let set_alert = {
        let change = change.clone();
        move |value: String| {
            if let Some(alerts) = chosen_alert(&value) {
                change(UsualChange {
                    alerts: Some(alerts),
                    ..UsualChange::default()
                });
            }
        }
    };
    let set_day_alert = {
        move |value: String| {
            if let Some(day_alerts) = chosen_alert(&value) {
                change(UsualChange {
                    day_alerts: Some(day_alerts),
                    ..UsualChange::default()
                });
            }
        }
    };
    let (alerts, alert) = alert_options(&usual.alerts, false);
    let (day_alerts, day_alert) = alert_options(&usual.day_alerts, true);
    rsx! {
        Choice {
            label: "Event length",
            about: "in {called}",
            options: lengths,
            chosen: usual.minutes.to_string(),
            onchange: set_length,
        }
        Choice { label: "Alert", about: "in {called}", options: alerts, chosen: alert, onchange: set_alert }
        Choice {
            label: "Alert of whole days",
            about: "in {called}",
            options: day_alerts,
            chosen: day_alert,
            onchange: set_day_alert,
        }
    }
}

/// The choices for a usual alert, and which one it is now. Other ones, set
/// elsewhere, are a choice as they are.
fn alert_options(now: &[Alert], all_day: bool) -> (Vec<(String, String)>, String) {
    let mut options = vec![("none".to_owned(), "None".to_owned())];
    options.extend(alert_times(all_day).iter().map(|before| {
        let words = words::alert(Alert::notification(*before), all_day);
        (before.to_string(), words)
    }));
    let chosen = match now {
        [] => "none".to_owned(),
        [one] if *one == Alert::notification(one.before) => one.before.to_string(),
        _ => "now".to_owned(),
    };
    if !options.iter().any(|(value, _)| *value == chosen) {
        options.push((chosen.clone(), words::alerts(now, all_day)));
    }
    (options, chosen)
}

/// The alerts of a value in [`alert_options`]. `None` for those there are now.
fn chosen_alert(value: &str) -> Option<Vec<Alert>> {
    match value {
        "none" => Some(Vec::new()),
        value => Some(vec![Alert::notification(value.parse().ok()?)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::By;

    #[test]
    fn alerts_from_elsewhere_stay_a_choice() {
        let (options, chosen) = alert_options(&[Alert::notification(15)], false);
        assert_eq!(chosen, "15");
        assert_eq!(options.len(), 11);
        assert_eq!(chosen_alert("15"), Some(vec![Alert::notification(15)]));
        assert_eq!(alert_options(&[], true).1, "none");
        assert_eq!(chosen_alert("none"), Some(Vec::new()));

        let mail = Alert {
            by: By::Email,
            before: 60,
        };
        let (options, chosen) = alert_options(&[mail, Alert::notification(5)], false);
        assert_eq!(chosen, "now");
        let words = "1 hour before, by email; 5 minutes before";
        assert_eq!(options.last().map(|(_, words)| &**words), Some(words));
        assert_eq!(chosen_alert("now"), None);
    }
}
