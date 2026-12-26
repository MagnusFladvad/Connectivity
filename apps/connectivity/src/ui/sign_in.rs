//! Signing in on Proton's own page (sketch accounts-2). With the password it is
//! in `password`.

use std::time::Duration;

use accounts_client::{
    AccountId, AccountInfo, Accounts, App, Failure, Service, SignIn, SignInState, Way, names,
};
use app_ui::parts::{Button, Card, Check, LinkButton, Look, Weight};
use app_ui::{Platform, use_platform};
use dioxus::prelude::*;

use super::home::{picture, used_in};
use super::{Page, Shared};
use crate::words;

/// How often to ask our own service how it goes. That costs Proton nothing.
pub(super) const LOOK: Duration = Duration::from_millis(400);

/// How far the sign-in is.
#[derive(Clone, Debug)]
enum Step {
    /// The user reads what it means.
    Read,
    /// Proton is asked for a link.
    Asking,
    /// The user signs in in the browser.
    Waiting(SignIn),
    /// Done.
    Done(AccountId),
    /// It ended without a session.
    Failed(String),
}

#[component]
pub fn SignInPage(again: Option<AccountId>) -> Element {
    let shared = Shared::use_it();
    let platform = use_platform();
    let mut understood = use_signal(|| false);
    let mut step = use_signal(|| Step::Read);
    let start = move |()| {
        let Some(client) = shared.client.peek().clone() else {
            return;
        };
        step.set(Step::Asking);
        spawn(async move {
            let end = sign_in(&client, platform, step).await;
            // Cancelled and started over meanwhile: this one has no say.
            step.set(match end {
                Ok(id) => Step::Done(id),
                Err(Failure::Gone) => return,
                Err(failure) => Step::Failed(failure.to_string()),
            });
        });
    };
    let cancel = move |()| {
        if let (Step::Waiting(sign_in), Some(client)) =
            (step.peek().clone(), shared.client.peek().clone())
        {
            spawn(async move {
                let _ = client.cancel_sign_in(&sign_in.id).await;
            });
        }
        step.set(Step::Read);
    };
    let again_id = again.clone();
    let account = again.and_then(|id| shared.account(&id));
    let title = title(account.as_ref(), Way::ProtonPage);
    let now = step();
    let at_rest = matches!(now, Step::Read | Step::Failed(_));
    rsx! {
        div { class: "page",
            h2 { "{title}" }
            div { class: "cards",
                div { class: "stack", "aria-live": "polite",
                    match now {
                        Step::Read | Step::Asking => rsx! {
                            Card { title: "Sign in on the Proton page", weight: Weight::Strong,
                                p { "This is for {Way::ProtonPage.app_names()}. Your browser opens the Proton sign-in page. Sign in there and allow the app. Then come back here." }
                                if let Some(account) = &account {
                                    p { "Sign in as {account.email}. Another account is added as a new one." }
                                }
                                p { class: "box",
                                    "{words::FULL_ACCESS} It gets its own session and the key to your data. It never sees your password, and it does not change the login in your browser."
                                }
                                Check {
                                    label: "I understand that this gives full access",
                                    checked: understood(),
                                    onchange: move |on| understood.set(on),
                                }
                                div { class: "buttons",
                                    Button {
                                        label: if matches!(now, Step::Asking) { "Asking Proton…" } else { "Continue to Proton" },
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
                            Card { title: "Waiting for Proton", weight: Weight::Strong,
                                if platform == Platform::Desktop {
                                    p { "Finish signing in in your browser. This page updates by itself." }
                                } else {
                                    p { "Open the Proton page, sign in there and come back. This page updates by itself." }
                                }
                                p { "The page shows this code: " strong { "{sign_in.code}" } }
                                div { class: "buttons",
                                    LinkButton {
                                        label: if platform == Platform::Desktop { "Open the page again" } else { "Open the Proton page" },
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
                            Card { title: "Sign-in did not finish", weight: Weight::Danger,
                                p { "{reason}" }
                                p { "Nothing was saved." }
                                div { class: "buttons",
                                    Button { label: "Try again", look: Look::Primary, onclick: move |()| step.set(Step::Read) }
                                }
                            }
                        },
                    }
                }
                div { class: "stack",
                    if at_rest {
                        OtherWay { again: again_id, way: Way::Password }
                    }
                    Card { title: "What the Proton page handles",
                        p { "Name and password, code, security key, recovery code, second password, QR code and a forgotten password." }
                    }
                    Card { title: "Several Proton accounts",
                        p { "Add them one at a time. Check the address on the Proton page before you allow it." }
                    }
                }
            }
        }
    }
}

/// What the page is called.
pub(super) fn title(account: Option<&AccountInfo>, way: Way) -> String {
    match account {
        None => "Add a Proton account".to_owned(),
        Some(account) => {
            let new = names(way.apps().filter(|&app| !account.is_signed_in_for(app)));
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
pub(super) fn OtherWay(again: Option<AccountId>, way: Way) -> Element {
    let shared = Shared::use_it();
    let (text, label) = match way {
        Way::ProtonPage => (
            "A security key works only on the Proton page in your browser. That sign-in is for \
             Drive only.",
            "Use the Proton page",
        ),
        Way::Password => (
            "Type your password here to sign in once for every app.",
            "Use your password",
        ),
    };
    rsx! {
        Card { title: "Sign in another way",
            p { "{text}" }
            div { class: "buttons",
                Button { label, onclick: move |()| shared.go(Page::SignIn(again.clone(), way)) }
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
        Card { title: "{account.name} is ready", weight: Weight::Strong,
            p { "{account.email} is signed in for {covered}." }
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
                Button { label: "Choose apps", onclick: move |()| shared.go(Page::Account(id.clone())) }
                Button { label: "Add another account", onclick: move |()| onagain.call(()) }
            }
        }
    }
}

/// Runs one sign-in to its end.
async fn sign_in(
    client: &Accounts,
    platform: Platform,
    mut step: Signal<Step>,
) -> Result<AccountId, Failure> {
    let begun = client.begin_sign_in(Service::Proton).await?;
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
