//! The window (docs/sketches, connectivity-1 to -7). What every window does is in
//! [`app_ui::window`].

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]

mod account;
mod home;
mod import;
mod password;
mod questions;
mod settings;
mod sign_in;

use std::ops::{Deref, DerefMut};

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Accounts, App, Failure, Service, Way};
use app_core::Behind;
use app_ui::Program;
use app_ui::parts::{Button, Frame, Icon, Look, Search, SideEntry, Status, StatusMark, letters};
use app_ui::window::{AccountsHeading, Shows, WentWrong, Window, signal};
use dioxus::prelude::*;

use crate::{Backend, Desk, claude, words};

use self::account::AccountPage;
use self::home::Home;
use self::questions::{Question, Questions};
use self::settings::SettingsPage;
use self::sign_in::{AddAccount, SignIn};

/// The app's window.
#[must_use]
pub fn program(backend: Backend) -> Program {
    Program::new("Connectivity", crate::APP_ID, Root).with(backend)
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    /// The apps and the accounts.
    Home,
    /// One account.
    Account(AccountId),
    /// Choosing the service of a new account.
    Add,
    /// Signing in to an account, at a service and in one way; to one that is
    /// there already, if named.
    SignIn(Option<AccountId>, Service, Way),
    /// What is the same for every account.
    Settings,
}

impl Page {
    /// Adding an account at a service.
    fn at(service: Service) -> Self {
        Self::SignIn(None, service, service.ways()[0])
    }

    /// Signing in to an account again, or for more apps.
    fn again(account: &AccountInfo) -> Self {
        let service = account.service;
        Self::SignIn(Some(account.id.clone()), service, service.ways()[0])
    }
}

/// What Connectivity's window shows.
struct Accounting;

impl Shows for Accounting {
    type Hub = Desk;
    type Page = Page;
    type Question = Question;

    fn is_passing(page: &Page) -> bool {
        matches!(page, Page::Add | Page::SignIn(..))
    }
}

/// What every part of the window shares.
#[derive(Clone, Copy)]
struct Shared {
    window: Window<Accounting>,
    /// What the user looks for on the start page.
    wanted: Signal<String>,
    /// Whether the Claude app may use the apps.
    claude: Signal<claude::State>,
}

impl Deref for Shared {
    type Target = Window<Accounting>;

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
        Self {
            window: Window::new(Page::Home),
            wanted: signal(String::new()),
            claude: signal(claude::state()),
        }
    }

    fn use_it() -> Self {
        use_context()
    }

    /// The way to the service, once there is one.
    fn client(self) -> Option<Accounts> {
        let hub = self.hub.peek().clone();
        hub.map(|hub| hub.accounts_client().clone())
    }

    /// Does something with the accounts, and shows how it went.
    fn act<F>(self, done: &str, action: impl FnOnce(Accounts) -> F + 'static)
    where
        F: Future<Output = Result<(), Failure>> + 'static,
    {
        self.window.act(done, |desk| {
            let action = action(desk.accounts_client().clone());
            async move { Ok(action.await?) }
        });
    }

    /// Shows how something on this computer went.
    fn done(self, text: &str, result: std::io::Result<()>) {
        self.hush();
        match result {
            Ok(()) => self.say(text),
            Err(error) => self.fail(error.to_string()),
        }
    }

    fn account(self, id: &AccountId) -> Option<AccountInfo> {
        self.accounts.read().iter().find(|a| &a.id == id).cloned()
    }

    /// An account's letter, decided among all of them.
    fn letters(self, id: &AccountId) -> String {
        let accounts = self.accounts.read();
        let names: Vec<&str> = accounts.iter().map(|one| one.name.as_str()).collect();
        let at = accounts.iter().position(|one| &one.id == id);
        at.map(|at| letters(&names).swap_remove(at))
            .unwrap_or_default()
    }

    /// Shows another page, and forgets what was looked for.
    fn go(mut self, page: Page) {
        self.wanted.set(String::new());
        self.window.go(page);
    }

    /// Opens an app's window.
    fn open(self, app: App) {
        self.hush();
        if let Err(error) = app.open() {
            self.fail(format!("Can't open {}: {error}", app.name()));
        }
    }
}

#[component]
fn Root() -> Element {
    let mut shared = use_context_provider(Shared::new);
    shared.window.use_it(&use_context::<Backend>());
    let page = (shared.page)();
    let question = (shared.question)().map(|question| rsx! { Questions { question } });
    let adding = page == Page::Add || matches!(page, Page::SignIn(None, ..));
    rsx! {
        style { {include_str!("connectivity.css")} }
        Frame {
            title: "Connectivity",
            icon: Icon::Grid,
            place: "{page:?}",
            search: rsx! {
                Search {
                    label: "Search apps and accounts",
                    value: (shared.wanted)(),
                    oninput: move |text| {
                        shared.go(Page::Home);
                        shared.wanted.set(text);
                    },
                }
            },
            actions: rsx! {
                Button {
                    label: "Add account",
                    look: Look::Primary,
                    icon: Icon::Add,
                    current: adding,
                    onclick: move |()| shared.go(Page::Add),
                }
                Button {
                    label: "Settings",
                    icon: Icon::Settings,
                    current: page == Page::Settings,
                    onclick: move |()| shared.go(Page::Settings),
                }
            },
            side: rsx! { Side {} },
            dialog: question,
            said: (shared.said)(),
            WentWrong { problem: shared.problem }
            match page {
                Page::Home => rsx! {
                    Home {}
                },
                Page::Account(id) => rsx! {
                    AccountPage { key: "{id}", id }
                },
                Page::Settings => rsx! {
                    SettingsPage {}
                },
                Page::Add => rsx! {
                    AddAccount {}
                },
                Page::SignIn(again, service, way) => rsx! {
                    SignIn { key: "{again:?} {service:?} {way:?}", again, service, way }
                },
            }
        }
    }
}

/// The entries at the side.
#[component]
fn Side() -> Element {
    let shared = Shared::use_it();
    let page = (shared.page)();
    rsx! {
        ul {
            SideEntry {
                label: "Home",
                icon: Icon::Home,
                current: page == Page::Home,
                onclick: move |()| shared.go(Page::Home),
            }
        }
        AccountsHeading { problem: shared.problem, onadd: move |()| shared.go(Page::Add) }
        ul {
            for account in (shared.accounts)() {
                SideEntry {
                    key: "{account.id}",
                    label: account.name.clone(),
                    mark: shared.letters(&account.id),
                    service: account.subtitle(),
                    end: (account.state != State::Active).then(|| rsx! { Standing { account: account.clone() } }),
                    current: page == Page::Account(account.id.clone()),
                    onclick: move |()| shared.go(Page::Account(account.id.clone())),
                }
            }
        }
    }
}

/// How an account stands, as its mark and word.
#[component]
fn Standing(
    account: AccountInfo,
    /// Also says since when.
    #[props(default)]
    whole: bool,
) -> Element {
    let (status, words) = match account.state {
        State::Paused { since, .. } if whole => (
            Status::Paused,
            format!("Paused since {}", words::time(since)),
        ),
        State::Paused { .. } => (Status::Paused, "Paused".to_owned()),
        State::SignIn => (Status::Failed, "Sign in again".to_owned()),
        State::Active if account.waiting_until.is_some() => (Status::Waiting, "Waiting".to_owned()),
        State::Active => (Status::Here, "Signed in".to_owned()),
    };
    rsx! {
        StatusMark { status, words }
    }
}

/// Reads the profiles of the accounts that may be used again.
fn refresh(shared: &Shared) {
    let shared = *shared;
    let ids: Vec<AccountId> = shared
        .accounts
        .peek()
        .iter()
        .filter(|account| account.state == State::Active)
        .map(|account| account.id.clone())
        .collect();
    shared.act(
        "The accounts are up to date.",
        async move |client: Accounts| {
            for id in ids {
                client.refresh(&id).await?;
            }
            Ok(())
        },
    );
}
