//! The settings that are the same in every app.

use accounts_client::{AccountInfo, Accounts};
use app_core::{Behind, Problem};
use dioxus::prelude::*;

use crate::look::Look;
use crate::parts::{Choice, Section, Switch};
use crate::window::{Shows, Window};

/// What to call a look in the settings.
fn words(look: Look) -> &'static str {
    match look {
        Look::Automatic => "Same as the computer",
        other => other.name(),
    }
}

impl<S: Shows> Window<S> {
    /// The section "In every app", which is first in every app's settings.
    pub fn every_app(self) -> Element {
        rsx! {
            EveryApp {
                accounts: self.accounts,
                onlook: move |look: Look| {
                    look.show();
                    match look.keep() {
                        Ok(()) => self.say("Saved."),
                        Err(error) => self.fail(format!("Can't store the settings: {error}")),
                    }
                },
                onnotices: move |on| {
                    let accounts = self.accounts.peek().clone();
                    self.act("Saved.", move |hub| async move {
                        Ok(set_notices(hub.accounts_client(), &accounts, on).await?)
                    });
                },
            }
        }
    }
}

async fn set_notices(client: &Accounts, accounts: &[AccountInfo], on: bool) -> Result<(), Problem> {
    for account in accounts {
        client.set_notify(&account.id, on).await?;
    }
    Ok(())
}

#[component]
fn EveryApp(
    accounts: Signal<Vec<AccountInfo>>,
    onlook: EventHandler<Look>,
    onnotices: EventHandler<bool>,
) -> Element {
    let mut chosen = use_signal(Look::read);
    let options = Look::ALL.map(|look| (look.word().to_owned(), words(look).to_owned()));
    let accounts = accounts.read();
    rsx! {
        Section { title: "In every app",
            Choice {
                label: "Light or dark",
                options: options.to_vec(),
                chosen: chosen().word(),
                onchange: move |word: String| {
                    if let Some(look) = Look::of(&word) {
                        chosen.set(look);
                        onlook.call(look);
                    }
                },
            }
            if !accounts.is_empty() {
                Switch {
                    label: "Notices",
                    hint: "When an account is paused, or a service has signed you out",
                    on: accounts.iter().all(|account| account.notify),
                    onchange: onnotices,
                }
            }
        }
    }
}
