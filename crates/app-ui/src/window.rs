//! What every app's window does, whatever it shows: it follows the accounts,
//! goes from page to page, asks questions, does what the user wants, and says
//! how that went.
//!
//! An app says what its pages and questions are ([`Shows`]), keeps a [`Window`]
//! in its own state, and calls [`Window::use_it`] in its root.

use std::sync::Arc;
use std::time::Duration;

use accounts_client::{AccountInfo, App};
use app_core::{Backend, Behind};
use dioxus::prelude::*;

use crate::parts::{Button, Icon, Look, Notice, SideEntry};

/// How often changes from elsewhere are looked for.
const LOOK: Duration = Duration::from_secs(60);
/// How long to wait before the accounts are asked for again.
const AGAIN: Duration = Duration::from_secs(3);
/// How long what was done stays on the page.
const SAID: Duration = Duration::from_secs(5);

/// What an app's window shows.
pub trait Shows: 'static {
    /// The app behind it.
    type Hub: Behind;
    /// Its pages.
    type Page: Clone + PartialEq + 'static;
    /// What it asks the user over a page.
    type Question: Clone + 'static;

    /// Whether the user only passes through this page, such as a search or a
    /// form, and doesn't go back to it.
    fn is_passing(page: &Self::Page) -> bool;
}

type Problem<S> = <<S as Shows>::Hub as Behind>::Problem;

/// What every part of a window shares. It belongs to the whole program: an
/// action outlives the dialog that started it.
pub struct Window<S: Shows> {
    /// The app, once it is connected.
    pub hub: Signal<Option<Arc<S::Hub>>>,
    /// The accounts, kept current.
    pub accounts: Signal<Vec<AccountInfo>>,
    /// The page that is shown.
    pub page: Signal<S::Page>,
    /// The page before, to go back to.
    pub before: Signal<S::Page>,
    /// What the user is asked.
    pub question: Signal<Option<S::Question>>,
    /// What the user did last is on its way.
    pub busy: Signal<bool>,
    /// Counts up when something changed, so that what is shown is read again.
    pub changes: Signal<u64>,
    /// What went wrong last.
    pub problem: Signal<Option<String>>,
    /// What went well last.
    pub said: Signal<String>,
}

impl<S: Shows> Clone for Window<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S: Shows> Copy for Window<S> {}

/// A signal of the whole program, not of the part that makes it.
#[must_use]
pub fn signal<T: 'static>(value: T) -> Signal<T> {
    Signal::new_in_scope(value, ScopeId::ROOT)
}

impl<S: Shows> Window<S> {
    /// A window that opens on this page.
    #[must_use]
    pub fn new(page: S::Page) -> Self {
        Self {
            hub: signal(None),
            accounts: signal(Vec::new()),
            before: signal(page.clone()),
            page: signal(page),
            question: signal(None),
            busy: signal(false),
            changes: signal(0),
            problem: signal(None),
            said: signal(String::new()),
        }
    }

    /// Keeps the accounts and what is shown current, for as long as the window
    /// is open. Call it once, in the app's root.
    pub fn use_it(self, backend: &Backend<S::Hub>) {
        let backend = backend.clone();
        use_future(move || {
            let backend = backend.clone();
            async move { follow_accounts(backend, &self).await }
        });
        use_future(move || async move { follow_changes(&self).await });
        let (said, mut shown) = (self.said, self.said);
        use_future(move || async move {
            loop {
                let now = said.peek().clone();
                tokio::time::sleep(SAID).await;
                // What came meanwhile gets its own time.
                if !now.is_empty() && *said.peek() == now {
                    shown.set(String::new());
                }
            }
        });
    }

    /// Does something, then reads again what is shown. Says `done`, or what
    /// went wrong.
    pub fn act<F>(self, done: &str, action: impl FnOnce(Arc<S::Hub>) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem<S>>> + 'static,
    {
        let done = done.to_owned();
        self.act_and_say(move |hub| {
            let action = action(hub);
            async move { action.await.map(|()| done) }
        });
    }

    /// The same, where the action knows what to say.
    pub fn act_and_say<F>(mut self, action: impl FnOnce(Arc<S::Hub>) -> F + 'static)
    where
        F: Future<Output = Result<String, Problem<S>>> + 'static,
    {
        let Some(hub) = self.hub.peek().clone() else {
            return;
        };
        self.hush();
        self.busy.set(true);
        dioxus::core::spawn_forever(async move {
            match action(hub).await {
                Ok(done) => self.said.set(done),
                Err(problem) => self.problem.set(Some(problem.to_string())),
            }
            self.busy.set(false);
            self.refresh();
        });
    }

    /// Reads again what is shown.
    pub fn refresh(mut self) {
        *self.changes.write() += 1;
    }

    /// Shows another page.
    pub fn go(mut self, page: S::Page) {
        let now = self.page.peek().clone();
        if now == page {
            return;
        }
        if !S::is_passing(&now) {
            self.before.set(now);
        }
        self.hush();
        self.page.set(page);
    }

    /// Goes back to the page before.
    pub fn back(self) {
        let before = self.before.peek().clone();
        self.go(before);
    }

    /// Asks the user something, over the page.
    pub fn ask(mut self, question: S::Question) {
        self.question.set(Some(question));
    }

    /// Takes the question away.
    pub fn close(mut self) {
        self.question.set(None);
    }

    /// Says that something went well.
    pub fn say(mut self, text: impl Into<String>) {
        self.said.set(text.into());
    }

    /// Copies a text, and says `done` once it worked.
    pub fn copy(self, text: &str, done: impl Into<String>) {
        // The page may be refused the clipboard; the second way works without.
        let script = format!(
            "const text = {};
            try {{ await navigator.clipboard.writeText(text); }} catch {{
                const field = document.createElement('textarea');
                field.value = text;
                document.body.append(field);
                field.select();
                const copied = document.execCommand('copy');
                field.remove();
                if (!copied) {{ return false; }}
            }}
            return true;",
            serde_json::json!(text)
        );
        let done = done.into();
        dioxus::core::spawn_forever(async move {
            if let Ok(serde_json::Value::Bool(true)) = document::eval(&script).await {
                self.say(done);
            } else {
                self.fail("It can't be copied here.");
            }
        });
    }

    /// Says that something went wrong.
    pub fn fail(mut self, problem: impl Into<String>) {
        self.problem.set(Some(problem.into()));
    }

    /// Takes away what was said about the thing before.
    pub fn hush(mut self) {
        self.problem.set(None);
        self.said.set(String::new());
    }

    /// Reads something, and again whenever anything changed.
    pub fn use_loaded<T: 'static, F>(
        self,
        read: impl Fn(Arc<S::Hub>) -> F + 'static,
    ) -> Resource<Result<T, Problem<S>>>
    where
        F: Future<Output = Result<T, Problem<S>>> + 'static,
    {
        use_resource(move || {
            let _ = self.changes.read();
            let hub = self.hub.read().clone();
            let answer = hub.map(&read);
            async move {
                match answer {
                    Some(answer) => answer.await,
                    None => std::future::pending().await,
                }
            }
        })
    }
}

/// Keeps the accounts current. If Connectivity's service ends, it's started
/// again.
async fn follow_accounts<S: Shows>(backend: Backend<S::Hub>, window: &Window<S>) {
    let mut window = *window;
    loop {
        let watched = async {
            let hub = backend.hub().await?;
            let watcher = hub.accounts_client().watch().await;
            let mut watcher = watcher.map_err(app_core::Problem::from)?;
            window.hub.set(Some(Arc::clone(&hub)));
            window.problem.set(None);
            loop {
                let accounts = watcher.next().await.map_err(app_core::Problem::from)?;
                hub.forget_gone(&accounts);
                window.accounts.set(accounts);
                window.refresh();
            }
        };
        let watched: Result<std::convert::Infallible, Problem<S>> = watched.await;
        match watched {
            Ok(never) => match never {},
            Err(problem) => window.fail(problem.to_string()),
        }
        tokio::time::sleep(AGAIN).await;
    }
}

/// Looks for changes from elsewhere.
async fn follow_changes<S: Shows>(window: &Window<S>) {
    loop {
        tokio::time::sleep(LOOK).await;
        let Some(hub) = window.hub.peek().clone() else {
            continue;
        };
        match hub.refresh().await {
            Ok(true) => window.refresh(),
            Ok(false) => {}
            Err(problem) => tracing::info!(%problem, "can't look for changes"),
        }
    }
}

/// What went wrong, above a page. Put it first in every
/// [`Frame`](crate::parts::Frame).
#[component]
pub fn WentWrong(
    /// What went wrong last.
    problem: Signal<Option<String>>,
) -> Element {
    let mut problem = problem;
    rsx! {
        if let Some(text) = problem() {
            Notice { title: "That did not work", danger: true,
                p { "{text}" }
                Button { label: "Close", icon: Icon::Close, onclick: move |()| problem.set(None) }
            }
        }
    }
}

/// Accounts and places that couldn't answer, above what the others did.
#[component]
pub fn Missing(
    /// Their names, and why in the user's words.
    failed: Vec<(String, String)>,
    /// Called when the user wants them asked again.
    onretry: EventHandler<()>,
) -> Element {
    if failed.is_empty() {
        return rsx! {};
    }
    rsx! {
        Notice { title: "Something is missing here", danger: true,
            for (name , problem) in failed {
                p { key: "{name}", "{name}: {problem}" }
            }
            Button { label: "Try again", onclick: move |()| onretry.call(()) }
        }
    }
}

/// Opens Connectivity, where accounts are added and set up.
fn open_connectivity(mut problem: Signal<Option<String>>) {
    if let Err(error) = App::Accounts.open() {
        problem.set(Some(format!("Can't open Connectivity: {error}")));
    }
}

/// What an app shows before it can use an account.
#[component]
pub fn NoAccounts(
    /// The app's name.
    app: String,
    /// Where it says that Connectivity can't be opened.
    problem: Signal<Option<String>>,
) -> Element {
    rsx! {
        Notice { title: "No accounts yet",
            p { "Add an account in Connectivity, and it appears here. If it is there already, let {app} use it." }
            Button {
                label: "Add an account",
                look: Look::Primary,
                icon: Icon::Add,
                onclick: move |()| open_connectivity(problem),
            }
        }
    }
}

/// The heading above the accounts at the side, with a button to add one.
#[component]
pub fn AccountsHeading(
    /// Where it says that Connectivity can't be opened.
    problem: Signal<Option<String>>,
    /// Called instead of opening Connectivity: in Connectivity itself.
    #[props(default)]
    onadd: Option<EventHandler<()>>,
) -> Element {
    rsx! {
        div { class: "heading",
            h2 { "Accounts" }
            Button {
                label: if onadd.is_some() { "Add an account" } else { "Add an account in Connectivity" },
                look: Look::Bare,
                icon: Icon::Add,
                icon_only: true,
                onclick: move |()| match &onadd {
                    Some(onadd) => onadd.call(()),
                    None => open_connectivity(problem),
                },
            }
        }
    }
}

/// The last entry of the side, which opens Connectivity.
#[component]
pub fn OpenConnectivity(
    /// Where it says that Connectivity can't be opened.
    problem: Signal<Option<String>>,
) -> Element {
    rsx! {
        ul { class: "last",
            SideEntry {
                label: "Open Connectivity",
                icon: Icon::Grid,
                current: false,
                onclick: move |()| open_connectivity(problem),
            }
        }
    }
}
