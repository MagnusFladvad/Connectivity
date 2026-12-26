//! The window, which is also the web page (docs/sketches, drive-1 to -4).

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]
#![allow(
    clippy::large_types_passed_by_value,
    reason = "`Shared` is a handful of handles, and handlers need their own"
)]

mod detail;
mod dialogs;
#[cfg(test)]
mod layout;
mod listing;
mod load;
mod manage;
mod send;
mod share;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, App, Service};
use app_ui::parts::{
    Announcement, Button, Card, Frame, Icon, LinkButton, Look, Menu, MenuEntry, Search, SideEntry,
    Weight,
};
use app_ui::{Platform, Program, use_platform};
use dioxus::prelude::*;

use self::dialogs::{Dialogs, Question};
use self::listing::Listing;
use self::manage::{Computers, Overview, TransfersPage, Versions};
use self::share::SharePage;
use crate::{Backend, Item, ItemId, Problem, Ready, Status, Transfer, written};

/// The app, for a window or a browser.
#[must_use]
pub fn program(backend: Backend) -> Program {
    Program::new("Drive", crate::APP_ID, Root).with(backend)
}

/// An item with its account.
#[derive(Clone, Debug, PartialEq)]
struct Here {
    account: AccountInfo,
    item: Item,
}

impl Here {
    fn key(&self) -> String {
        written(&self.account.id, &self.item.id)
    }
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    /// The default account's files, once it is known.
    Start,
    Recent,
    Shared,
    Deleted,
    Search(String),
    /// A folder; the top one if none is named.
    Folder(AccountId, Option<ItemId>),
    Computers(AccountId),
    SharedByMe(AccountId),
    SharedWithMe(AccountId),
    Trash(AccountId),
    Share(AccountId, ItemId),
    Versions(AccountId, ItemId),
    Transfers,
    Settings,
}

impl Page {
    /// The account it belongs to, if only one.
    fn account(&self) -> Option<&AccountId> {
        match self {
            Self::Folder(id, _)
            | Self::Computers(id)
            | Self::SharedByMe(id)
            | Self::SharedWithMe(id)
            | Self::Trash(id)
            | Self::Share(id, _)
            | Self::Versions(id, _) => Some(id),
            _ => None,
        }
    }
}

/// How the items of a folder are sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Changed,
    Name,
    Size,
}

/// What every part of the window shares. It belongs to the whole program: an
/// action outlives the dialog that started it.
#[derive(Clone, Copy)]
struct Shared {
    ready: Signal<Option<Ready>>,
    /// The accounts, kept current.
    accounts: Signal<Vec<AccountInfo>>,
    page: Signal<Page>,
    /// The page before, to go back to.
    before: Signal<Page>,
    /// The items the user picked on this page.
    picked: Signal<Vec<Here>>,
    /// The folder shown, where new things go.
    folder: Signal<Option<Here>>,
    question: Signal<Option<Question>>,
    transfers: Signal<Vec<Transfer>>,
    order: Signal<Order>,
    tiles: Signal<bool>,
    /// Counts up when something changed, so that what is shown is read again.
    changes: Signal<u64>,
    /// What went wrong last.
    problem: Signal<Option<String>>,
    /// What went well last.
    said: Signal<String>,
}

impl Shared {
    fn new() -> Self {
        fn signal<T: 'static>(value: T) -> Signal<T> {
            Signal::new_in_scope(value, ScopeId::ROOT)
        }
        Self {
            ready: signal(None),
            accounts: signal(Vec::new()),
            page: signal(Page::Start),
            before: signal(Page::Start),
            picked: signal(Vec::new()),
            folder: signal(None),
            question: signal(None),
            transfers: signal(Vec::new()),
            order: signal(Order::Changed),
            tiles: signal(false),
            changes: signal(0),
            problem: signal(None),
            said: signal(String::new()),
        }
    }

    fn use_it() -> Self {
        use_context()
    }

    /// Does something, then reads again what is shown. Says `done`, or what
    /// went wrong.
    fn act<F>(mut self, done: &str, action: impl FnOnce(Ready) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem>> + 'static,
    {
        let Some(ready) = self.ready.peek().clone() else {
            return;
        };
        self.problem.set(None);
        self.said.set(String::new());
        let done = done.to_owned();
        dioxus::core::spawn_forever(async move {
            match action(ready).await {
                Ok(()) => self.said.set(done),
                Err(problem) => self.problem.set(Some(problem.to_string())),
            }
            self.refresh();
        });
    }

    fn refresh(mut self) {
        *self.changes.write() += 1;
    }

    fn go(mut self, page: Page) {
        let now = self.page.peek().clone();
        if now == page {
            return;
        }
        if !matches!(now, Page::Search(_)) {
            self.before.set(now);
        }
        self.picked.set(Vec::new());
        self.folder.set(None);
        self.problem.set(None);
        self.said.set(String::new());
        self.page.set(page);
    }

    fn back(self) {
        let before = self.before.peek().clone();
        self.go(before);
    }

    fn ask(mut self, question: Question) {
        self.question.set(Some(question));
    }

    fn say(mut self, text: impl Into<String>) {
        self.said.set(text.into());
    }

    fn account(self, id: &AccountId) -> Option<AccountInfo> {
        self.accounts.read().iter().find(|a| &a.id == id).cloned()
    }

    fn default_account(self) -> Option<AccountInfo> {
        let accounts = self.accounts.read();
        let default = accounts.iter().find(|a| a.is_default(App::Drive));
        default.or(accounts.first()).cloned()
    }

    /// The account that new things go to from this page.
    fn account_here(self) -> Option<AccountInfo> {
        let here = self.page.read().account().cloned();
        here.and_then(|id| self.account(&id))
            .or_else(|| self.default_account())
    }
}

/// The service's own page for files.
fn website(service: Service) -> &'static str {
    match service {
        Service::Proton => "https://drive.proton.me/",
    }
}

/// Keeps the accounts current. If the service ends, it's started again.
async fn follow_accounts(backend: Backend, mut shared: Shared) {
    loop {
        let watched = async {
            let ready = backend.ready().await?;
            let mut watcher = ready.hub.accounts_client().watch().await?;
            shared.ready.set(Some(ready));
            shared.problem.set(None);
            loop {
                let accounts = watcher.next().await?;
                shared.accounts.set(accounts);
            }
        };
        let watched: Result<std::convert::Infallible, Problem> = watched.await;
        match watched {
            Ok(never) => match never {},
            Err(problem) => shared.problem.set(Some(problem.to_string())),
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

/// Keeps the transfers current, and brings up what needs the user.
async fn follow_transfers(backend: Backend, mut shared: Shared) {
    let ready = loop {
        match backend.ready().await {
            Ok(ready) => break ready,
            Err(_) => tokio::time::sleep(std::time::Duration::from_secs(3)).await,
        }
    };
    let mut changed = ready.transfers.watch();
    let mut over: Vec<u64> = ready
        .transfers
        .list()
        .iter()
        .filter(|transfer| transfer.status.is_over())
        .map(|transfer| transfer.id)
        .collect();
    loop {
        let now = ready.transfers.list();
        over.retain(|id| now.iter().any(|t| t.id == *id && t.status.is_over()));
        for transfer in &now {
            if transfer.status.is_over() && !over.contains(&transfer.id) {
                over.push(transfer.id);
                ended(shared, transfer);
            }
        }
        shared.transfers.set(now);
        if changed.changed().await.is_err() {
            return;
        }
        // Every byte counts as a change; a few times a second is enough.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

fn ended(mut shared: Shared, transfer: &Transfer) {
    match &transfer.status {
        Status::Failed(Problem::NameTaken { .. }) if shared.question.peek().is_none() => {
            shared.ask(Question::Taken(transfer.id, transfer.name.clone()));
        }
        Status::Failed(problem) => {
            let text = format!("{}: {problem}", transfer.name);
            shared.problem.set(Some(text));
        }
        Status::Done => {
            shared.say(match &transfer.result {
                Some(path) => format!("{} is in {}.", transfer.name, path.display()),
                None => format!("{} is done.", transfer.name),
            });
            // A download changes nothing at the service.
            if !matches!(transfer.job, crate::Job::Download { .. }) {
                shared.refresh();
            }
        }
        _ => {}
    }
}

#[component]
fn Root() -> Element {
    let shared = use_context_provider(Shared::new);
    let backend = use_context::<Backend>();
    use_future({
        let backend = backend.clone();
        move || follow_accounts(backend.clone(), shared)
    });
    use_future(move || follow_transfers(backend.clone(), shared));
    let page = (shared.page)();
    let question = (shared.question)().map(|question| rsx! { Dialogs { question } });
    let wanted = match &page {
        Page::Search(text) => text.clone(),
        _ => String::new(),
    };
    rsx! {
        style { {include_str!("drive.css")} }
        Frame {
            title: "Drive",
            search: rsx! {
                Search {
                    label: "Search files in all accounts",
                    value: wanted,
                    oninput: move |text: String| {
                        if text.is_empty() {
                            shared.back();
                        } else {
                            shared.go(Page::Search(text));
                        }
                    },
                }
            },
            actions: rsx! { Actions {} },
            side: rsx! { Side {} },
            dialog: question,
            Announcement { text: (shared.said)() }
            if let Some(problem) = (shared.problem)() {
                ProblemCard { problem }
            }
            Shown { page }
        }
    }
}

/// What went wrong, and what the user can do.
#[component]
fn ProblemCard(problem: String) -> Element {
    let mut shared = Shared::use_it();
    let service = shared.account_here().map(|account| account.service);
    rsx! {
        div { class: "page", role: "alert",
            Card { title: "That did not work", weight: Weight::Danger,
                p { "{problem}" }
                div { class: "buttons",
                    if !shared.transfers.read().is_empty() {
                        Button { label: "Show transfers", onclick: move |()| shared.go(Page::Transfers) }
                    }
                    if let Some(service) = service {
                        LinkButton { label: "Open in browser", href: website(service) }
                    }
                    Button { label: "Close", icon: Icon::Close, onclick: move |()| shared.problem.set(None) }
                }
            }
        }
    }
}

/// The page itself.
#[component]
fn Shown(page: Page) -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    if shared.ready.read().is_none() {
        return rsx! {
            div { class: "page", role: "status", p { "Starting…" } }
        };
    }
    if accounts.is_empty() && !matches!(page, Page::Transfers) {
        return rsx! { NoAccounts {} };
    }
    // An account that is gone takes its pages with it.
    let gone = page
        .account()
        .is_some_and(|id| !accounts.iter().any(|a| &a.id == id));
    if page == Page::Start || gone {
        return rsx! { ToDefault {} };
    }
    let shown = match page {
        Page::Transfers => rsx! { TransfersPage {} },
        Page::Settings => rsx! { Overview {} },
        Page::Computers(account) => rsx! { Computers { key: "{account}", account } },
        Page::Share(account, item) => rsx! { SharePage { key: "{account}/{item}", account, item } },
        Page::Versions(account, item) => {
            rsx! { Versions { key: "{account}/{item}", account, item } }
        }
        page => {
            // Typing goes on in the same page.
            let key = match &page {
                Page::Search(_) => "search".to_owned(),
                page => format!("{page:?}"),
            };
            rsx! { Listing { key: "{key}", page } }
        }
    };
    // Keys count only inside something: without this, the page of another
    // account would keep showing the first one.
    rsx! { {shown} }
}

/// Goes to the default account's files.
#[component]
fn ToDefault() -> Element {
    let shared = Shared::use_it();
    use_effect(move || {
        if let Some(account) = shared.default_account() {
            shared.go(Page::Folder(account.id, None));
        }
    });
    rsx! {}
}

#[component]
fn NoAccounts() -> Element {
    rsx! {
        div { class: "page",
            h2 { "Your files in every account" }
            Card { title: "No accounts yet", weight: Weight::Strong,
                p { "Add an account in the Accounts app, and its files appear here." }
                ManageAccounts { primary: true }
            }
        }
    }
}

/// Opens the Accounts app, which is on the computer Drive runs on.
#[component]
fn ManageAccounts(#[props(default)] primary: bool) -> Element {
    let mut shared = Shared::use_it();
    if use_platform() == Platform::Web {
        return rsx! {
            p { class: "quiet", "Manage accounts in the Accounts app." }
        };
    }
    rsx! {
        div { class: "buttons",
            Button {
                label: "Manage accounts",
                look: if primary { Look::Primary } else { Look::Bare },
                onclick: move |()| {
                    if let Err(error) = open_accounts() {
                        shared.problem.set(Some(format!("Can't open Accounts: {error}")));
                    }
                },
            }
        }
    }
}

fn open_accounts() -> std::io::Result<()> {
    const PROGRAM: &str = "connectivity-accounts";
    let beside = std::env::current_exe()
        .ok()
        .map(|here| here.with_file_name(PROGRAM))
        .filter(|path| path.exists());
    let mut child = std::process::Command::new(beside.unwrap_or_else(|| PROGRAM.into()))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The buttons of the top bar.
#[component]
fn Actions() -> Element {
    let shared = Shared::use_it();
    let picked = shared.picked.read().clone();
    let folder = shared.folder.read().clone();
    let account = shared.account_here();
    // The page at the service for what is shown here.
    let shown = match picked.as_slice() {
        [one] => Some(one.clone()),
        _ => folder.clone(),
    };
    let href = shown
        .as_ref()
        .and_then(|here| load::web_page(shared, here))
        .or_else(|| {
            account
                .as_ref()
                .map(|account| website(account.service).to_owned())
        });
    let folder_page = folder
        .as_ref()
        .and_then(|here| load::web_page(shared, here))
        .or_else(|| {
            account
                .as_ref()
                .map(|account| website(account.service).to_owned())
        });
    let usable = account.is_some();
    rsx! {
        if usable {
            Button {
                label: "Upload",
                look: Look::Primary,
                icon: Icon::Add,
                onclick: move |()| shared.ask(Question::Upload),
            }
            Menu { label: "New",
                MenuEntry { label: "Upload files and folders", onclick: move |()| shared.ask(Question::Upload) }
                MenuEntry { label: "New folder", onclick: move |()| shared.ask(Question::NewFolder) }
                if let Some(href) = folder_page {
                    MenuEntry { label: "New document or spreadsheet, in the browser", href }
                }
            }
        }
        Button {
            label: "Refresh",
            look: Look::Bare,
            icon: Icon::Refresh,
            icon_only: true,
            onclick: move |()| shared.refresh(),
        }
        if let Some(href) = href {
            LinkButton { label: "Open in browser", href }
        }
        Button {
            label: "Settings",
            icon: Icon::Settings,
            onclick: move |()| shared.go(Page::Settings),
        }
    }
}

/// The entries at the side.
#[component]
fn Side() -> Element {
    let shared = Shared::use_it();
    let page = (shared.page)();
    let accounts = shared.accounts.read().clone();
    let default = shared.default_account();
    let mut opened = use_signal(Vec::<AccountId>::new);
    let running = shared
        .transfers
        .read()
        .iter()
        .filter(|t| !t.status.is_over())
        .count();
    let entry = |label: &str, to: Page| {
        let current = page == to;
        rsx! {
            SideEntry { label, current, onclick: move |()| shared.go(to.clone()) }
        }
    };
    let entries = |account: &AccountInfo| {
        let id = &account.id;
        let in_folder = matches!(&page, Page::Folder(of, _) if of == id);
        let to = Page::Folder(id.clone(), None);
        rsx! {
            SideEntry { label: "My files", current: in_folder, onclick: move |()| shared.go(to.clone()) }
            {entry("Computers", Page::Computers(id.clone()))}
            {entry("Shared by me", Page::SharedByMe(id.clone()))}
            {entry("Shared with me", Page::SharedWithMe(id.clone()))}
            {entry("Trash", Page::Trash(id.clone()))}
        }
    };
    let others: Vec<AccountInfo> = accounts
        .iter()
        .filter(|account| default.as_ref().is_none_or(|d| d.id != account.id))
        .cloned()
        .collect();
    rsx! {
        if let Some(default) = &default {
            ul {
                {entry("Recent, all accounts", Page::Recent)}
                {entry("Shared, all accounts", Page::Shared)}
                {entry("Deleted, all accounts", Page::Deleted)}
            }
            h2 { "{default.name}" }
            ul { {entries(default)} }
        }
        if !others.is_empty() {
            h2 { "Other accounts" }
            ul {
                for account in others {
                    li { key: "{account.id}",
                        button {
                            r#type: "button",
                            "aria-expanded": if opened.read().contains(&account.id) { "true" } else { "false" },
                            onclick: {
                                let id = account.id.clone();
                                move |_| {
                                    let mut opened = opened.write();
                                    match opened.iter().position(|one| *one == id) {
                                        Some(at) => drop(opened.remove(at)),
                                        None => opened.push(id.clone()),
                                    }
                                }
                            },
                            app_ui::parts::Picture {
                                icon: if opened.read().contains(&account.id) { Icon::Down } else { Icon::Next },
                            }
                            span { class: "grow", "{account.name}" }
                            if account.state != State::Active {
                                span { class: "badge", "Stopped" }
                            }
                        }
                        if opened.read().contains(&account.id) {
                            ul { class: "indent", "aria-label": "{account.name}", {entries(&account)} }
                        }
                    }
                }
            }
        }
        div { class: "last",
            ul {
                SideEntry {
                    label: "Transfers",
                    current: page == Page::Transfers,
                    count: (running > 0).then_some(running),
                    onclick: move |()| shared.go(Page::Transfers),
                }
            }
            ManageAccounts {}
        }
    }
}
