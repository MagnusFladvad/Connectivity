//! Adding an account with the login that a browser has (sketch connectivity-2).

use accounts_client::{AccountId, Accounts, BrowserLogin, Failure, LoginState, Service};
use app_ui::parts::{Button, Check, LinkButton, Look, Notice};
use dioxus::prelude::*;

use super::sign_in::{Above, Part, Ready, title};
use super::{Page, Shared};

/// How far it is.
#[derive(Clone, Debug)]
enum Step {
    /// The browsers are read, and the service is asked about their logins.
    Looking,
    Found(Vec<BrowserLogin>),
    Adding,
    Done(AccountId),
    Failed(String),
}

/// What tells logins apart for the user.
fn who(login: &BrowserLogin) -> String {
    let browser = match &login.profile {
        Some(profile) => format!("{}, {profile}", login.browser),
        None => login.browser.clone(),
    };
    match &login.address {
        Some(address) => format!("{address} in {browser}"),
        None => format!("The login in {browser}"),
    }
}

#[component]
pub fn ImportPage(again: Option<AccountId>, service: Service) -> Element {
    let name = service.name();
    let shared = Shared::use_it();
    let step = use_signal(|| Step::Looking);
    let mut chosen = use_signal(Vec::<String>::new);
    let mut understood = use_signal(|| false);
    let look = move || {
        let (mut step, mut chosen) = (step, chosen);
        let Some(client) = shared.client() else {
            return;
        };
        step.set(Step::Looking);
        chosen.set(Vec::new());
        spawn(async move {
            step.set(match client.browser_logins(service).await {
                Ok(found) => Step::Found(found),
                Err(failure) => Step::Failed(failure.to_string()),
            });
        });
    };
    use_hook(look);
    let add = move |ids: Vec<String>| {
        let mut step = step;
        let Some(client) = shared.client() else {
            return;
        };
        step.set(Step::Adding);
        spawn(async move {
            step.set(match import(&client, ids).await {
                Ok(id) => Step::Done(id),
                Err(failure) => Step::Failed(failure.to_string()),
            });
        });
    };
    let account = again.and_then(|id| shared.account(&id));
    let heading = title(account.as_ref(), service, accounts_client::Way::Browser);
    let again_button = rsx! {
        div { class: "buttons",
            LinkButton { label: "Open {name} in browser", href: service.website() }
            Button { label: "Look again", onclick: move |()| look() }
        }
    };
    rsx! {
        Above { title: heading, service, again: account.is_some() }
        div { "aria-live": "polite",
            match step() {
                Step::Looking | Step::Adding => rsx! {
                    Part { title: "Asking {name}…",
                        p { "This takes a few seconds." }
                        Button { label: "Cancel", onclick: move |()| shared.go(Page::Home) }
                    }
                },
                Step::Done(id) => rsx! {
                    Ready { id, onagain: move |()| shared.go(Page::Add) }
                },
                Step::Failed(reason) => rsx! {
                    Notice { title: "This did not finish", danger: true,
                        p { "{reason}" }
                        p { "Nothing was saved." }
                        {again_button}
                    }
                },
                Step::Found(found) => {
                    // Signing in again takes the login of this account only.
                    let usable: Vec<BrowserLogin> = found
                        .iter()
                        .filter(|login| login.state == LoginState::Works)
                        .filter(|login| match &account {
                            Some(account) => {
                                login.added
                                    && login.address.as_ref().is_none_or(|it| *it == account.email)
                            }
                            None => !login.added,
                        })
                        .cloned()
                        .collect();
                    let has = |state| found.iter().any(|login| login.state == state);
                    if !usable.is_empty() {
                        let ready = understood() && !chosen().is_empty();
                        rsx! {
                            Part { title: "Import from your browser",
                                p { "You are signed in to {name} here. Choose the accounts to add." }
                                for login in usable.iter() {
                                    Check {
                                        key: "{login.id}",
                                        label: who(login),
                                        checked: chosen().contains(&login.id),
                                        onchange: {
                                            let id = login.id.clone();
                                            move |on| {
                                                chosen.write().retain(|other| *other != id);
                                                if on {
                                                    chosen.write().push(id.clone());
                                                }
                                            }
                                        },
                                    }
                                }
                                p { class: "box",
                                    "This gives Connectivity full access to the account. The login is kept on this computer, in its keyring. It is the same login as in the browser, so signing out in one place may sign you out in the other."
                                }
                                Check {
                                    label: "I understand that this gives full access",
                                    checked: understood(),
                                    onchange: move |on| understood.set(on),
                                }
                                div { class: "buttons",
                                    Button {
                                        label: if usable.len() == 1 { "Import this login" } else { "Import these logins" },
                                        look: Look::Primary,
                                        disabled: !ready,
                                        hint: if ready { None } else { Some("First choose an account and tick that you understand.".to_owned()) },
                                        onclick: move |()| add(chosen()),
                                    }
                                    Button { label: "Cancel", onclick: move |()| shared.go(Page::Home) }
                                }
                            }
                            Part { title: "Is the account not listed?",
                                p { "Sign in to {name} in your browser, then look again. Browsers are only read when you ask for it." }
                                {again_button}
                            }
                        }
                    } else if has(LoginState::WebAccessOff) {
                        rsx! {
                            Notice { title: "Web access is off",
                                p { "{name} lets no web page or app see this account. Turn on web access in the settings of an Apple device, then look again." }
                                {again_button}
                            }
                        }
                    } else if has(LoginState::Ended) {
                        rsx! {
                            Notice { title: "The login in the browser has ended",
                                p { "Sign in to {name} in your browser again, then look again. Nothing was saved." }
                                {again_button}
                            }
                        }
                    } else {
                        let all_added = account.is_none() && found.iter().any(|login| login.added);
                        rsx! {
                            Part { title: "No login was found",
                                if all_added {
                                    p { "Every login that was found is already added." }
                                } else {
                                    p { "You are not signed in to {name} in a browser on this computer." }
                                }
                                p { "Sign in to {name} in your browser, with \"Keep me signed in\" ticked, then look again. The browser handles every step, such as the password and codes." }
                                {again_button}
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Imports these logins, and returns the first account.
async fn import(client: &Accounts, ids: Vec<String>) -> Result<AccountId, Failure> {
    let added = client.import_logins(ids).await?;
    added.into_iter().next().ok_or(Failure::Gone)
}
