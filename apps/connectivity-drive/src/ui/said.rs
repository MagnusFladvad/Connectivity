//! What went well, where the user can still do something about it. The shared
//! message has no buttons, so this one is Drive's own.

use std::time::Duration;

use dioxus::prelude::*;

use super::{Here, Shared, hands, menu};
use crate::{Mount, Rule, Spot};

/// What went well, and what the user can do about it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Said {
    pub text: String,
    pub offer: Option<Offer>,
}

/// What a notice has a button for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Offer {
    /// To take these out of the trash again.
    PutBack(Vec<Here>),
    /// To give something its rule again.
    Rule(Spot, Rule),
    /// To mount this again.
    Mount(Mount),
    /// To move these back to where they were.
    MoveBack(Vec<Here>),
    /// To stop the transfers of a batch, and whether there are several.
    Stop(u64, bool),
}

impl From<&str> for Said {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl From<String> for Said {
    fn from(text: String) -> Self {
        Self { text, offer: None }
    }
}

impl Said {
    pub fn offering(text: impl Into<String>, offer: Offer) -> Self {
        Self {
            text: text.into(),
            offer: Some(offer),
        }
    }
}

impl Offer {
    /// How long it stays.
    fn time(&self) -> Duration {
        match self {
            // Until all of it is over, which is said then.
            Self::Stop(..) => Duration::from_hours(24),
            _ => Duration::from_secs(10),
        }
    }

    /// What its button is called.
    fn name(&self) -> &'static str {
        match self {
            Self::PutBack(_) | Self::MoveBack(_) | Self::Rule(..) | Self::Mount(_) => "Undo",
            Self::Stop(_, true) => "Stop all",
            Self::Stop(_, false) => "Stop",
        }
    }

    pub(super) fn take(&self, shared: Shared) {
        match self {
            Self::PutBack(items) => menu::restore(shared, items),
            Self::MoveBack(items) => hands::move_back(shared, items),
            Self::Rule(spot, rule) => {
                let (spot, rule) = (spot.clone(), *rule);
                shared.choose(move |chosen| chosen.rules.set(spot, Some(rule)));
            }
            Self::Mount(mount) => {
                let mount = mount.clone();
                shared.choose(move |chosen| chosen.mounts.push(mount));
            }
            Self::Stop(batch, _) => {
                if let Some(drive) = shared.hub.peek().as_ref() {
                    drive.transfers.stop_all(*batch);
                }
            }
        }
    }
}

impl Shared {
    /// Shows a notice for a while.
    pub(super) fn say(mut self, said: impl Into<Said>) {
        let Said { text, offer } = said.into();
        let number = self.offered.peek().0 + 1;
        let Some(offer) = offer else {
            self.offered.set((number, None));
            self.window.say(text);
            return;
        };
        let time = offer.time();
        self.window.say("");
        self.offered.set((number, Some((text, offer))));
        dioxus::core::spawn_forever(async move {
            tokio::time::sleep(time).await;
            if self.offered.peek().0 == number {
                self.withdraw();
            }
        });
    }

    /// Takes the offer away.
    pub(super) fn withdraw(mut self) {
        if self.offered.peek().1.is_some() {
            self.offered.write().1 = None;
        }
    }
}

/// What went well, and a button. Its place is always on the page, so that
/// screen readers read what comes there.
#[component]
pub(super) fn Offered() -> Element {
    let shared = Shared::use_it();
    let offered = shared.offered.read().1.clone();
    rsx! {
        div { class: "message offer", role: "status",
            if let Some((text, offer)) = offered {
                span { "{text}" }
                button {
                    r#type: "button",
                    onclick: move |_| {
                        shared.withdraw();
                        offer.take(shared);
                    },
                    "{offer.name()}"
                }
            }
        }
    }
}
