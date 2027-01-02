//! Signing in: the service, and the way (sketch connectivity-2). With the
//! password it is in `password`.

use std::time::Duration;

use accounts_client::{
    AccountId, AccountInfo, Accounts, App, Failure, Service, SignInState, Way, names,
};
use app_ui::parts::{Button, Check, Line, LinkButton, Look, Notice, Section, TitleBar};
use app_ui::{Platform, use_platform};
use dioxus::prelude::*;

use super::home::{picture, used_in};
use super::import::ImportPage;
use super::password::PasswordPage;
use super::{Page, Shared};
use crate::{services, words};

/// How often to ask our own service how it goes. That costs the service nothing.
pub(super) const LOOK: Duration = Duration::from_millis(400);

/// How far the sign-in is.
#[derive(Clone, Debug)]
enum Step {
    /// The user reads what it means.
    Read,
    /// The service is asked for a link.
    Asking,
    /// The user signs in in the browser.
    Waiting(accounts_client::SignIn),
    /// Done.
    Done(AccountId),
    /// It ended without a session.
    Failed(String),
}

/// Choosing the service of a new account.
#[component]
pub fn AddAccount() -> Element {
    let shared = Shared::use_it();
    rsx! {
        TitleBar { title: "Add an account" }
        Section { title: "Choose a service",
            ul {
                for &service in Service::ALL {
                    li { key: "{service:?}", class: "thing",
                        button {
                            class: "open",
                            r#type: "button",
                            onclick: move |_| shared.go(Page::at(service)),
                            "{service.name()} "
                            small { "{apps_of(service)}" }
                        }
                        span { class: "way quiet", "{sentence(service.ways()[0])}" }
                    }
                }
            }
            p { class: "quiet", "You sign in once, and every app that the service has something for can use it." }
        }
    }
}

/// What apps can use a service.
fn apps_of(service: Service) -> String {
    let apps = names(service.apps(service.ways()[0]));
    if apps.is_empty() {
        "No app can use it yet".to_owned()
    } else {
        apps
    }
}

/// How the user signs in, as a sentence of its own.
fn sentence(way: Way) -> &'static str {
    match way {
        Way::Password => "With your password",
        Way::ServicePage => "On the service's own page",
        Way::Browser => "Import from your browser",
    }
}

/// The sign-in.
#[component]
pub fn SignIn(again: Option<AccountId>, service: Service, way: Way) -> Element {
    match way {
        Way::Password => rsx! { PasswordPage { again, service } },
        Way::ServicePage => rsx! { OnItsPage { again, service } },
        Way::Browser => rsx! { ImportPage { again, service } },
    }
}

/// What is above every sign-in: its title, and the service with a way to
/// another one.
#[component]
pub(super) fn Above(title: String, service: Service, again: bool) -> Element {
    let shared = Shared::use_it();
    rsx! {
        TitleBar { title }
        if !again {
            Section { title: "Service",
                Line { label: service.name(),
                    Button { label: "Change", about: "the service", onclick: move |()| shared.go(Page::Add) }
                }
            }
        }
    }
}

/// A part of the sign-in: a heading, and text that isn't too wide to read.
#[component]
pub(super) fn Part(title: String, children: Element) -> Element {
    rsx! {
        Section { title,
            div { class: "text narrow", {children} }
        }
    }
}

/// Signing in on the service's own page.
#[component]
fn OnItsPage(again: Option<AccountId>, service: Service) -> Element {
    let name = service.name();
    let shared = Shared::use_it();
    let platform = use_platform();
    let mut understood = use_signal(|| false);
    let mut step = use_signal(|| Step::Read);
    let start = move |()| {
        let Some(client) = shared.client() else {
            return;
        };
        step.set(Step::Asking);
        spawn(async move {
            let end = sign_in(&client, service, platform, step).await;
            // Cancelled and started over meanwhile: this one has no say.
            step.set(match end {
                Ok(id) => Step::Done(id),
                Err(Failure::Gone) => return,
                Err(failure) => Step::Failed(failure.to_string()),
            });
        });
    };
    let cancel = move |()| {
        if let (Step::Waiting(sign_in), Some(client)) = (step.peek().clone(), shared.client()) {
            spawn(async move {
                let _ = client.cancel_sign_in(&sign_in.id).await;
            });
        }
        step.set(Step::Read);
    };
    let again_id = again.clone();
    let account = again.and_then(|id| shared.account(&id));
    let title = title(account.as_ref(), service, Way::ServicePage);
    let now = step();
    let at_rest = matches!(now, Step::Read | Step::Failed(_));
    rsx! {
            Above { title, service, again: account.is_some() }
                div { "aria-live": "polite",
                    match now {
                        Step::Read | Step::Asking => rsx! {
                            Part { title: "Sign in on the {name} page",
                                p { "This is for {names(service.apps(Way::ServicePage))}. Your browser opens the {name} sign-in page. Sign in there and allow the app. Then come back here." }
                                if let Some(account) = &account {
                                    p { "Sign in as {account.email}. Another account is added as a new one." }
                                }
                                p { class: "box",
                                    "{words::full_access(service)} It gets its own session and the key to your data. It never sees your password, and it does not change the login in your browser."
                                }
                                Check {
                                    label: "I understand that this gives full access",
                                    checked: understood(),
                                    onchange: move |on| understood.set(on),
                                }
                                div { class: "buttons",
                                    Button {
                                        label: if matches!(now, Step::Asking) { "Asking {name}…" } else { "Continue to {name}" },
                                        look: Look::Primary,
                                        disabled: !understood() || matches!(now, Step::Asking),
                                        hint: if understood() { None } else { Some("First tick that you understand.".to_owned()) },
                                        onclick: start,
                                    }
                                    Button { label: "Cancel", onclick: move |()| shared.go(Page::Home) }
                                }
                            }
                        },
                        Step::Waiting(sign_in) => rsx! {
                            Part { title: "Waiting for {name}",
                                if platform == Platform::Desktop {
                                    p { "Finish signing in in your browser. This page updates by itself." }
                                } else {
                                    p { "Open the {name} page, sign in there and come back. This page updates by itself." }
                                }
                                p { "The page shows this code: " strong { "{sign_in.code}" } }
                                div { class: "buttons",
                                    LinkButton {
                                        label: if platform == Platform::Desktop { "Open the page again".to_owned() } else { format!("Open the {name} page") },
                                        look: if platform == Platform::Desktop { Look::Plain } else { Look::Primary },
                                        href: sign_in.url.clone(),
                                    }
                                    Button { label: "Cancel", onclick: cancel }
                                }
                            }
                        },
                        Step::Done(id) => {
                            rsx! {
                                Ready {
                                    id,
                                    onagain: move |()| {
                                        understood.set(false);
                                        step.set(Step::Read);
                                    },
                                }
                            }
                        }
                        Step::Failed(reason) => rsx! {
                            Notice { title: "Sign-in did not finish", danger: true,
                                p { "{reason}" }
                                p { "Nothing was saved." }
                                div { class: "buttons",
                                    Button { label: "Try again", look: Look::Primary, onclick: move |()| step.set(Step::Read) }
                                }
                            }
                        },
                    }
                }
                div {
                    if at_rest {
                        OtherWay { again: again_id, service, way: Way::Password }
                    }
                    Part { title: "What the {name} page handles",
                        p { "{services::sign_in_page(service)}" }
                    }
                    Part { title: "Several {name} accounts",
                        p { "Add them one at a time. Check the address on the {name} page before you allow it." }
                    }
                }
    }
}

/// What the page is called.
pub(super) fn title(account: Option<&AccountInfo>, service: Service, way: Way) -> String {
    match account {
        None => format!("Add a {} account", service.name()),
        Some(account) => {
            let new = names(
                service
                    .apps(way)
                    .filter(|&app| !account.is_signed_in_for(app)),
            );
            if new.is_empty() {
                format!("Sign in to {} again", account.name)
            } else {
                format!("Sign in to {} for {new}", account.name)
            }
        }
    }
}

/// The other way to sign in, and what it is for.
#[component]
pub(super) fn OtherWay(again: Option<AccountId>, service: Service, way: Way) -> Element {
    let shared = Shared::use_it();
    let (text, label) = match way {
        Way::ServicePage => (
            format!(
                "{} That sign-in is for {} only.",
                services::why_its_page(service),
                names(service.apps(way))
            ),
            format!("Use the {} page", service.name()),
        ),
        Way::Browser => (
            services::sign_in_page(service).to_owned(),
            "Use your browser's login".to_owned(),
        ),
        Way::Password => (
            "Type your password here to sign in once for every app.".to_owned(),
            "Use your password".to_owned(),
        ),
    };
    rsx! {
        Part { title: "Sign in another way",
            p { "{text}" }
            div { class: "buttons",
                Button { label, onclick: move |()| shared.go(Page::SignIn(again.clone(), service, way)) }
            }
        }
    }
}

/// The end of a sign-in that worked.
#[component]
pub(super) fn Ready(id: AccountId, onagain: EventHandler<()>) -> Element {
    let shared = Shared::use_it();
    let on_the_desktop = use_platform() == Platform::Desktop;
    let Some(account) = shared.account(&id) else {
        // The list comes a moment later.
        return rsx! {};
    };
    let apps: Vec<App> = used_in(&account)
        .filter(|app| on_the_desktop && app.find().is_some())
        .collect();
    let covered = names(used_in(&account));
    rsx! {
        Notice { title: "{account.name} is ready",
            if covered.is_empty() {
                p { "It is added. No app can use {account.service.name()} yet." }
            } else {
                p { "{account.email} is signed in for {covered}." }
            }
            if !apps.is_empty() {
                div { class: "buttons",
                    for (at , app) in apps.into_iter().enumerate() {
                        Button {
                            key: "{app:?}",
                            label: "Open {app.name()}",
                            icon: picture(app),
                            look: if at == 0 { Look::Primary } else { Look::Plain },
                            onclick: move |()| shared.open(app),
                        }
                    }
                }
            }
            div { class: "buttons",
                Button {
                    label: if covered.is_empty() { "Show the account" } else { "Choose apps" },
                    onclick: move |()| shared.go(Page::Account(id.clone())),
                }
                Button { label: "Add another account", onclick: move |()| onagain.call(()) }
            }
        }
    }
}

/// Runs one sign-in to its end.
async fn sign_in(
    client: &Accounts,
    service: Service,
    platform: Platform,
    mut step: Signal<Step>,
) -> Result<AccountId, Failure> {
    let begun = client.begin_sign_in(service).await?;
    step.set(Step::Waiting(begun.clone()));
    // In a browser the user follows the link on the page.
    let _ = platform.open(&begun.url);
    loop {
        match client.sign_in_state(&begun.id).await? {
            SignInState::Done(id) => return Ok(id),
            SignInState::Failed(reason) => return Err(Failure::Service(reason)),
            // Only a sign-in with the password asks for more.
            _ => tokio::time::sleep(LOOK).await,
        }
    }
}
