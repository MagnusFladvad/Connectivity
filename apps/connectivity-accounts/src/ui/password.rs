//! Signing in with the password (sketch accounts-2c).

use accounts_client::{AccountId, Accounts, Failure, SignInState, Typed, Way};
use app_ui::parts::{Button, Card, Check, LinkButton, Look, TextField, Weight};
use dioxus::prelude::*;

use super::sign_in::{LOOK, OtherWay, Ready, title};
use super::{Page, Shared};
use crate::words;

/// How far the sign-in is.
#[derive(Clone, Debug)]
enum Step {
    /// The user types the password.
    Form,
    /// It runs: its ID once it has one, and what it waits for.
    Running(Option<String>, SignInState),
}

#[component]
pub fn PasswordPage(again: Option<AccountId>) -> Element {
    let shared = Shared::use_it();
    let account = again.as_ref().and_then(|id| shared.account(id));
    let known = account.as_ref().map(|account| account.email.clone());
    let mut address = use_signal(|| known.clone().unwrap_or_default());
    let mut password = use_signal(String::new);
    let mut understood = use_signal(|| false);
    let mut step = use_signal(|| Step::Form);
    let ready = understood() && !address.read().trim().is_empty() && !password.read().is_empty();
    let start = move |()| {
        if !ready {
            return;
        }
        let Some(client) = shared.client.peek().clone() else {
            return;
        };
        let typed = Typed(std::mem::take(&mut *password.write()));
        step.set(Step::Running(None, SignInState::Waiting));
        spawn(async move {
            match follow(&client, &address.peek().clone(), typed, step).await {
                // Cancelled and started over meanwhile: this one has no say.
                Ok(()) | Err(Failure::Gone) => {}
                Err(failure) => {
                    let failed = SignInState::Failed(failure.to_string());
                    step.set(Step::Running(None, failed));
                }
            }
        });
    };
    let answer = move |typed: String| {
        let (Step::Running(Some(id), _), Some(client)) =
            (step.peek().clone(), shared.client.peek().clone())
        else {
            return;
        };
        spawn(async move {
            step.set(match client.answer_sign_in(&id, Typed(typed)).await {
                Ok(()) => Step::Running(Some(id), SignInState::Waiting),
                Err(failure) => Step::Running(None, SignInState::Failed(failure.to_string())),
            });
        });
    };
    let cancel = move |()| {
        if let (Step::Running(Some(id), _), Some(client)) =
            (step.peek().clone(), shared.client.peek().clone())
        {
            spawn(async move {
                let _ = client.cancel_sign_in(&id).await;
            });
        }
        step.set(Step::Form);
    };
    let apps = Way::Password.app_names();
    let now = step();
    let at_rest = matches!(now, Step::Form | Step::Running(_, SignInState::Failed(_)));
    rsx! {
        div { class: "page",
            h2 { "{title(account.as_ref(), Way::Password)}" }
            div { class: "cards",
                div { class: "stack", "aria-live": "polite",
                    match now {
                        Step::Form => rsx! {
                            Card { title: "Sign in with your password", weight: Weight::Strong,
                                p { "Proton lets {apps} in only after a sign-in with your password, typed here. {Way::ProtonPage.app_names()} does not need this." }
                                if let Some(known) = known {
                                    p { "Address: " strong { "{known}" } }
                                } else {
                                    TextField {
                                        label: "Address",
                                        value: address(),
                                        oninput: move |text| address.set(text),
                                    }
                                }
                                TextField {
                                    label: "Password",
                                    value: password(),
                                    kind: "password",
                                    oninput: move |text| password.set(text),
                                    onenter: start,
                                }
                                p { class: "box", "{words::PASSWORD_ACCESS}" }
                                Check {
                                    label: "I understand that this gives full access",
                                    checked: understood(),
                                    onchange: move |on| understood.set(on),
                                }
                                div { class: "buttons",
                                    Button {
                                        label: "Sign in",
                                        look: Look::Primary,
                                        disabled: !ready,
                                        hint: (!ready).then(|| "First fill in the fields and tick that you understand.".to_owned()),
                                        onclick: start,
                                    }
                                    Button { label: "Cancel", onclick: move |()| shared.go(Page::All(None)) }
                                }
                            }
                        },
                        Step::Running(_, SignInState::Waiting) => rsx! {
                            Card { title: "Asking Proton…", weight: Weight::Strong,
                                p { "This takes a few seconds." }
                                div { class: "buttons",
                                    Button { label: "Cancel", onclick: cancel }
                                }
                            }
                        },
                        Step::Running(_, SignInState::HumanCheck { url }) => rsx! {
                            Card { title: "Proton wants to know that you are a person", weight: Weight::Strong,
                                p { "Open the Proton page and solve the puzzle there. Then come back here and continue." }
                                div { class: "buttons",
                                    LinkButton { label: "Open the Proton page", look: Look::Primary, href: url }
                                    Button { label: "I have done it", onclick: move |()| answer(String::new()) }
                                    Button { label: "Cancel", onclick: cancel }
                                }
                            }
                        },
                        Step::Running(_, SignInState::Code { wrong }) => rsx! {
                            Ask {
                                key: "code {wrong}",
                                title: "Second step",
                                text: "Type the code from your authenticator app.",
                                label: "Code",
                                error: wrong.then(|| "Proton did not accept that code. Type a new one.".to_owned()),
                                onanswer: answer,
                                oncancel: cancel,
                            }
                        },
                        Step::Running(_, SignInState::SecondPassword { wrong }) => rsx! {
                            Ask {
                                key: "password {wrong}",
                                title: "Second password",
                                text: "This account has a second password, which opens your mail and calendars.",
                                label: "Second password",
                                kind: "password",
                                error: wrong.then(|| "That password did not open them. Try again.".to_owned()),
                                onanswer: answer,
                                oncancel: cancel,
                            }
                        },
                        Step::Running(_, SignInState::Done(id)) => rsx! {
                            Ready {
                                id,
                                way: Way::Password,
                                onagain: move |()| shared.go(Page::SignIn(None, Way::Password)),
                            }
                        },
                        Step::Running(_, SignInState::Failed(reason)) => rsx! {
                            Card { title: "Sign-in did not finish", weight: Weight::Danger,
                                p { "{reason}" }
                                p { "Nothing was saved, and nothing is tried again by itself." }
                                div { class: "buttons",
                                    Button { label: "Try again", look: Look::Primary, onclick: move |()| step.set(Step::Form) }
                                }
                            }
                        },
                    }
                }
                div { class: "stack",
                    if at_rest {
                        OtherWay { again, way: Way::ProtonPage }
                    }
                    Card { title: "Security keys",
                        p { "A security key works only on the Proton page. An account whose only second step is a security key can't be used in {apps} yet." }
                    }
                }
            }
        }
    }
}

/// One question to the user in a sign-in that goes on.
#[component]
fn Ask(
    title: String,
    text: String,
    label: String,
    #[props(default = "text")] kind: &'static str,
    error: Option<String>,
    onanswer: EventHandler<String>,
    oncancel: EventHandler<()>,
) -> Element {
    let mut typed = use_signal(String::new);
    let send = move |()| {
        if !typed.peek().trim().is_empty() {
            onanswer.call(std::mem::take(&mut *typed.write()));
        }
    };
    rsx! {
        Card { title, weight: Weight::Strong,
            p { "{text}" }
            TextField {
                label,
                value: typed(),
                kind,
                focus: true,
                error,
                oninput: move |text| typed.set(text),
                onenter: send,
            }
            div { class: "buttons",
                Button { label: "Continue", look: Look::Primary, onclick: send }
                Button { label: "Cancel", onclick: move |()| oncancel.call(()) }
            }
        }
    }
}

/// Runs one sign-in, and shows what it waits for.
async fn follow(
    client: &Accounts,
    address: &str,
    password: Typed,
    mut step: Signal<Step>,
) -> Result<(), Failure> {
    let id = client.sign_in_with_password(address, password).await?;
    step.set(Step::Running(Some(id.clone()), SignInState::Waiting));
    loop {
        let state = client.sign_in_state(&id).await?;
        // Only what is new: the user may be typing.
        let is_new = !matches!(&*step.peek(), Step::Running(_, shown) if *shown == state);
        if is_new {
            step.set(Step::Running(Some(id.clone()), state.clone()));
        }
        if state.is_over() {
            return Ok(());
        }
        tokio::time::sleep(LOOK).await;
    }
}
