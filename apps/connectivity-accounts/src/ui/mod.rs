//! The window, which is also the web page (docs/sketches, accounts-1 to -8).

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]

mod defaults;
mod overview;
mod password;
mod questions;
mod sign_in;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Accounts, App, Failure, Service, Way};
use app_ui::Program;
use app_ui::parts::{
    Announcement, Button, Card, Frame, Icon, LinkButton, Look, Search, SideEntry, Weight,
};
use dioxus::prelude::*;

use self::defaults::Defaults;
use self::overview::Overview;
use self::password::PasswordPage;
use self::questions::{Question, Questions};
use self::sign_in::SignInPage;

/// The app, for a window or a browser.
#[must_use]
pub fn program() -> Program {
    Program::new("Accounts", crate::APP_ID, Root)
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    /// The list, and the account chosen in it.
    All(Option<AccountId>),
    /// Signing in to an account; to one that is there already, if named.
    SignIn(Option<AccountId>, Way),
    /// Defaults and order.
    Defaults,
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

    fn account(self, id: &AccountId) -> Option<AccountInfo> {
        self.accounts.read().iter().find(|a| &a.id == id).cloned()
    }

    fn go(mut self, page: Page) {
        self.page.set(page);
        self.problem.set(None);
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
        page: Signal::new_in_scope(Page::All(None), ScopeId::ROOT),
        question: Signal::new_in_scope(None, ScopeId::ROOT),
        problem: Signal::new_in_scope(None, ScopeId::ROOT),
        said: Signal::new_in_scope(String::new(), ScopeId::ROOT),
    });
    use_future(move || follow(shared));
    let mut wanted = use_signal(String::new);
    let page = (shared.page)();
    let accounts = (shared.accounts)();

    let actions = rsx! {
        Button {
            label: "Add account",
            look: Look::Primary,
            icon: Icon::Add,
            onclick: move |()| shared.go(Page::SignIn(None, Way::ProtonPage)),
        }
        Button {
            label: "Refresh",
            look: Look::Bare,
            icon: Icon::Refresh,
            icon_only: true,
            onclick: move |()| refresh(shared),
        }
        LinkButton { label: "Open Proton in browser", href: Service::Proton.website() }
    };
    let side = rsx! {
        ul {
            SideEntry {
                label: "All accounts",
                current: page == Page::All(None),
                count: accounts.len(),
                onclick: move |()| shared.go(Page::All(None)),
            }
            SideEntry {
                label: "Add account",
                current: matches!(page, Page::SignIn(..)),
                onclick: move |()| shared.go(Page::SignIn(None, Way::ProtonPage)),
            }
            SideEntry {
                label: "Default accounts",
                current: page == Page::Defaults,
                onclick: move |()| shared.go(Page::Defaults),
            }
        }
        if !accounts.is_empty() {
            h2 { "Your accounts" }
            ul {
                for account in accounts.iter().cloned() {
                    SideEntry {
                        key: "{account.id}",
                        label: account.name.clone(),
                        icon: if account.state == State::Active { Icon::Person } else { Icon::Warning },
                        current: page == Page::All(Some(account.id.clone())),
                        onclick: move |()| shared.go(Page::All(Some(account.id.clone()))),
                    }
                }
            }
        }
    };
    let question = (shared.question)().map(|question| rsx! { Questions { question } });
    rsx! {
        Frame {
            title: "Accounts",
            search: rsx! {
                Search {
                    label: "Search accounts",
                    value: wanted(),
                    oninput: move |text| {
                        wanted.set(text);
                        shared.go(Page::All(None));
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
                Page::All(chosen) => rsx! {
                    Overview { chosen, wanted: wanted() }
                },
                Page::SignIn(again, Way::ProtonPage) => rsx! {
                    SignInPage { key: "{again:?}", again }
                },
                Page::SignIn(again, Way::Password) => rsx! {
                    PasswordPage { key: "{again:?}", again }
                },
                Page::Defaults => rsx! {
                    Defaults {}
                },
            }
        }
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
