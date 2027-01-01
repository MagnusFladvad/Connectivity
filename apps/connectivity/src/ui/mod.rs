//! The window, which is also the web page (docs/sketches, connectivity-1 to -3 and -7).

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]

mod account;
mod home;
mod password;
mod questions;
mod settings;
mod sign_in;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Accounts, App, Failure, Service, Way};
use app_ui::Program;
use app_ui::parts::{
    Announcement, Button, Card, Frame, Icon, Look, Menu, MenuEntry, Search, SideEntry, Weight,
};
use dioxus::prelude::*;

use crate::claude;

use self::account::AccountPage;
use self::home::Home;
use self::questions::{Question, Questions};
use self::settings::SettingsPage;
use self::sign_in::SignIn;

/// The app, for a window or a browser.
#[must_use]
pub fn program() -> Program {
    Program::new("Connectivity", crate::APP_ID, Root).in_the_look_before()
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    /// The apps and the accounts.
    Home,
    /// One account.
    Account(AccountId),
    /// Signing in to an account, at a service and in one way; to one that is
    /// there already, if named.
    SignIn(Option<AccountId>, Service, Way),
    /// What is the same for every account.
    Settings,
}

impl Page {
    /// Adding an account at a service.
    fn add(service: Service) -> Self {
        Self::SignIn(None, service, service.ways()[0])
    }

    /// Signing in to an account again, or for more apps.
    fn again(account: &AccountInfo) -> Self {
        let service = account.service;
        Self::SignIn(Some(account.id.clone()), service, service.ways()[0])
    }
}

/// What every part of the window shares.
#[derive(Clone, Copy)]
struct Shared {
    /// The connection, once there is one.
    client: Signal<Option<Accounts>>,
    /// The accounts, kept current.
    accounts: Signal<Vec<AccountInfo>>,
    page: Signal<Page>,
    question: Signal<Option<Question>>,
    /// What went wrong last.
    problem: Signal<Option<String>>,
    /// What went well last, for screen readers.
    said: Signal<String>,
    /// Whether the Claude app may use the apps.
    claude: Signal<claude::State>,
}

impl Shared {
    fn use_it() -> Self {
        use_context()
    }

    /// Does something with the accounts, and shows what went wrong.
    fn act<F>(mut self, done: &str, action: impl FnOnce(Accounts) -> F + 'static)
    where
        F: Future<Output = Result<(), Failure>> + 'static,
    {
        let Some(client) = self.client.peek().clone() else {
            return;
        };
        self.problem.set(None);
        self.said.set(String::new());
        let done = done.to_owned();
        // Not tied to the dialog that asked, which closes at once.
        dioxus::core::spawn_forever(async move {
            match action(client).await {
                Ok(()) => self.said.set(done),
                Err(failure) => self.problem.set(Some(failure.to_string())),
            }
        });
    }

    /// Shows how something on this computer went.
    fn done(mut self, text: &str, result: std::io::Result<()>) {
        match result {
            Ok(()) => {
                self.problem.set(None);
                self.said.set(text.to_owned());
            }
            Err(error) => self.problem.set(Some(error.to_string())),
        }
    }

    fn account(self, id: &AccountId) -> Option<AccountInfo> {
        self.accounts.read().iter().find(|a| &a.id == id).cloned()
    }

    fn go(mut self, page: Page) {
        self.page.set(page);
        self.problem.set(None);
    }

    /// Opens an app's window.
    fn open(mut self, app: App) {
        self.problem.set(None);
        if let Err(error) = app.open() {
            let text = format!("Can't open {}: {error}", app.name());
            self.problem.set(Some(text));
        }
    }

    fn ask(mut self, question: Question) {
        self.question.set(Some(question));
    }
}

/// Keeps the list current for as long as the window is open. If the service
/// ends, it's started again.
async fn follow(mut shared: Shared) {
    loop {
        let failure = match watch(&mut shared).await {
            Ok(never) => match never {},
            Err(failure) => failure,
        };
        shared.problem.set(Some(failure.to_string()));
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

async fn watch(shared: &mut Shared) -> Result<std::convert::Infallible, Failure> {
    let client = Accounts::connect(App::Accounts).await?;
    let mut watcher = client.watch().await?;
    shared.client.set(Some(client));
    shared.problem.set(None);
    loop {
        let accounts = watcher.next().await?;
        shared.accounts.set(accounts);
    }
}

#[component]
fn Root() -> Element {
    // They belong to the whole program, since `act` outlives any part of it.
    let shared = use_context_provider(|| Shared {
        client: Signal::new_in_scope(None, ScopeId::ROOT),
        accounts: Signal::new_in_scope(Vec::new(), ScopeId::ROOT),
        page: Signal::new_in_scope(Page::Home, ScopeId::ROOT),
        question: Signal::new_in_scope(None, ScopeId::ROOT),
        problem: Signal::new_in_scope(None, ScopeId::ROOT),
        said: Signal::new_in_scope(String::new(), ScopeId::ROOT),
        claude: Signal::new_in_scope(claude::state(), ScopeId::ROOT),
    });
    use_future(move || follow(shared));
    let mut wanted = use_signal(String::new);
    let page = (shared.page)();
    let accounts = (shared.accounts)();
    let mut services: Vec<Service> = accounts.iter().map(|a| a.service).collect();
    services.sort_by_key(|service| service.name());
    services.dedup();

    let actions = rsx! {
        Button {
            label: "Add account",
            look: Look::Primary,
            icon: Icon::Add,
            onclick: move |()| shared.go(Page::add(Service::ALL[0])),
        }
        Button {
            label: "Refresh",
            look: Look::Bare,
            icon: Icon::Refresh,
            icon_only: true,
            onclick: move |()| refresh(shared),
        }
        if !services.is_empty() {
            Menu { label: "Open in browser",
                for service in services {
                    MenuEntry { key: "{service:?}", label: service.name(), href: service.website() }
                }
            }
        }
        Button {
            label: "Settings",
            icon: Icon::Settings,
            onclick: move |()| shared.go(Page::Settings),
        }
    };
    let side = rsx! {
        ul {
            SideEntry {
                label: "Home",
                current: page == Page::Home,
                onclick: move |()| shared.go(Page::Home),
            }
        }
        if !accounts.is_empty() {
            h2 { "Accounts" }
            ul {
                for account in accounts.iter().cloned() {
                    SideEntry {
                        key: "{account.id}",
                        label: account.name.clone(),
                        service: about(&account),
                        icon: if account.state == State::Active { Icon::Person } else { Icon::Warning },
                        current: page == Page::Account(account.id.clone()),
                        onclick: move |()| shared.go(Page::Account(account.id.clone())),
                    }
                }
            }
        }
    };
    let question = (shared.question)().map(|question| rsx! { Questions { question } });
    rsx! {
        Frame {
            title: "Connectivity",
            place: "{shared.page:?}",
            search: rsx! {
                Search {
                    label: "Search apps and accounts",
                    value: wanted(),
                    oninput: move |text| {
                        wanted.set(text);
                        shared.go(Page::Home);
                    },
                }
            },
            actions,
            side,
            dialog: question,
            Announcement { text: (shared.said)() }
            if let Some(problem) = (shared.problem)() {
                div { class: "page", role: "alert",
                    Card { title: "That did not work", weight: Weight::Danger,
                        p { "{problem}" }
                    }
                }
            }
            match page {
                Page::Home => rsx! {
                    Home { wanted: wanted() }
                },
                Page::Account(id) => rsx! {
                    AccountPage { key: "{id}", id }
                },
                Page::Settings => rsx! {
                    SettingsPage {}
                },
                Page::SignIn(again, service, way) => rsx! {
                    SignIn { key: "{again:?} {service:?} {way:?}", again, service, way }
                },
            }
        }
    }
}

/// What goes under an account's name at the side.
fn about(account: &AccountInfo) -> String {
    let about = account.subtitle();
    if account.state == State::Active {
        about
    } else {
        format!("{about}. Stopped")
    }
}

/// Reads the profiles of the accounts that may be used again.
fn refresh(shared: Shared) {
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
