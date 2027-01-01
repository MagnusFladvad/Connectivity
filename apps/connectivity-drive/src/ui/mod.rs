//! The window, which is also the web page (docs/sketches, Drive).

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
mod hands;
#[cfg(test)]
mod layout;
mod listing;
mod load;
mod manage;
mod menu;
mod send;
mod share;
mod upload;

use std::collections::HashMap;
use std::time::Duration;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, App, Service};
use app_ui::parts::{
    Button, Card, Frame, Icon, LinkButton, Look, Picture, Search, SideEntry, Weight,
};
use app_ui::{Platform, Program, use_platform, words};
use dioxus::prelude::*;

use self::dialogs::{Dialogs, Question, Target};
use self::hands::{Clip, Hands};
use self::listing::Listing;
use self::manage::{Computers, Overview, TransfersPage};
use self::menu::{ItemMenu, Subject};
use self::upload::DropZone;
use crate::services::website;
use crate::{Backend, Item, ItemId, Job, Problem, Ready, Status, Transfer, written};

/// The app, for a window or a browser.
#[must_use]
pub fn program(backend: Backend) -> Program {
    Program::new("Drive", crate::APP_ID, Root)
        .in_the_look_before()
        .with(backend)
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
    /// The accounts, as folders. The first page.
    All,
    Recent,
    Shared,
    Trash,
    Search(String),
    /// A folder; the top one if none is named.
    Folder(AccountId, Option<ItemId>),
    Computers(AccountId),
    Transfers,
    Settings,
}

impl Page {
    /// The account it belongs to, if only one.
    fn account(&self) -> Option<&AccountId> {
        match self {
            Self::Folder(id, _) | Self::Computers(id) => Some(id),
            _ => None,
        }
    }

    /// A text that changes with the page. Typing in the search goes on in the
    /// same one.
    fn place(&self) -> String {
        match self {
            Self::Search(_) => "search".to_owned(),
            page => format!("{page:?}"),
        }
    }
}

/// How the items of a page are sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Name,
    Changed,
    Size,
}

/// What went well, and what the user can do about it.
#[derive(Clone, Debug, PartialEq)]
struct Said {
    text: String,
    offer: Option<Offer>,
}

/// What a notice has a button for.
#[derive(Clone, Debug, PartialEq)]
enum Offer {
    /// To take these out of the trash again.
    PutBack(Vec<Here>),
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
    fn offering(text: impl Into<String>, offer: Offer) -> Self {
        Self {
            text: text.into(),
            offer: Some(offer),
        }
    }

    /// How long it stays.
    fn time(&self) -> Duration {
        match self.offer {
            // Until all of it is over, which is said then.
            Some(Offer::Stop(..)) => Duration::from_hours(24),
            Some(_) => Duration::from_secs(10),
            None => Duration::from_secs(5),
        }
    }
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
    /// The items that are ticked on this page.
    ticked: Signal<Vec<Here>>,
    /// The one that was ticked last: Shift selects from there.
    anchor: Signal<Option<String>>,
    /// The items of this page, in the order shown.
    shown: Signal<Vec<Here>>,
    /// What was cut or copied here.
    clip: Signal<Option<Clip>>,
    /// What is dragged, until it is let go.
    dragging: Signal<Vec<Here>>,
    /// What was dragged last. A file explorer may tell only later where it went.
    dragged: Signal<Vec<Here>>,
    /// Whether the page is being told if Ctrl is held.
    is_told_of_ctrl: Signal<bool>,
    /// Where each batch of transfers goes, until all of it is over.
    places: Signal<HashMap<u64, String>>,
    /// The folder shown.
    folder: Signal<Option<Here>>,
    question: Signal<Option<Question>>,
    /// What the upload dialog has: paths, or in a browser only names.
    chosen: Signal<Vec<std::path::PathBuf>>,
    /// What the open menu is for, and where the pointer was.
    menu: Signal<Option<(Subject, menu::Pointer)>>,
    transfers: Signal<Vec<Transfer>>,
    /// What the user sorts by. Nothing: each page has an order of its own.
    order: Signal<Option<Order>>,
    tiles: Signal<bool>,
    /// Counts up when something changed, so that what is shown is read again.
    changes: Signal<u64>,
    /// What went wrong last.
    problem: Signal<Option<String>>,
    /// What went well last, and its number.
    said: Signal<(u64, Option<Said>)>,
}

impl Shared {
    fn new() -> Self {
        fn signal<T: 'static>(value: T) -> Signal<T> {
            Signal::new_in_scope(value, ScopeId::ROOT)
        }
        Self {
            ready: signal(None),
            accounts: signal(Vec::new()),
            page: signal(Page::All),
            before: signal(Page::All),
            ticked: signal(Vec::new()),
            anchor: signal(None),
            shown: signal(Vec::new()),
            clip: signal(None),
            dragging: signal(Vec::new()),
            dragged: signal(Vec::new()),
            is_told_of_ctrl: signal(false),
            places: signal(HashMap::new()),
            folder: signal(None),
            question: signal(None),
            chosen: signal(Vec::new()),
            menu: signal(None),
            transfers: signal(Vec::new()),
            order: signal(None),
            tiles: signal(false),
            changes: signal(0),
            problem: signal(None),
            said: signal((0, None)),
        }
    }

    fn use_it() -> Self {
        use_context()
    }

    /// Does something, then reads again what is shown. Says `done`, or what
    /// went wrong.
    fn act<F>(mut self, done: impl Into<Said>, action: impl FnOnce(Ready) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem>> + 'static,
    {
        let Some(ready) = self.ready.peek().clone() else {
            return;
        };
        self.quiet();
        let done = done.into();
        dioxus::core::spawn_forever(async move {
            match action(ready).await {
                Ok(()) => self.say(done),
                Err(problem) => self.problem.set(Some(problem.to_string())),
            }
            self.refresh();
        });
    }

    fn refresh(mut self) {
        *self.changes.write() += 1;
    }

    /// Takes away what was said last.
    fn quiet(mut self) {
        self.problem.set(None);
        self.said.write().1 = None;
    }

    fn go(mut self, page: Page) {
        let now = self.page.peek().clone();
        if now == page {
            return;
        }
        // Chosen for folders, it would hide the best or the newest elsewhere.
        if !matches!((&now, &page), (Page::Folder(..), Page::Folder(..))) {
            self.order.set(None);
        }
        if !matches!(now, Page::Search(_)) {
            self.before.set(now);
        }
        self.ticked.set(Vec::new());
        self.anchor.set(None);
        self.shown.set(Vec::new());
        self.folder.set(None);
        self.quiet();
        self.page.set(page);
    }

    fn back(self) {
        let before = self.before.peek().clone();
        self.go(before);
    }

    fn ask(mut self, question: Question) {
        self.problem.set(None);
        self.question.set(Some(question));
    }

    /// Shows a notice for a while.
    fn say(mut self, said: impl Into<Said>) {
        let said = said.into();
        let time = said.time();
        let number = self.said.peek().0 + 1;
        self.said.set((number, Some(said)));
        dioxus::core::spawn_forever(async move {
            tokio::time::sleep(time).await;
            if self.said.peek().0 == number {
                self.said.write().1 = None;
            }
        });
    }

    fn account(self, id: &AccountId) -> Option<AccountInfo> {
        self.accounts.read().iter().find(|a| &a.id == id).cloned()
    }

    /// The account of this page, if it is one's.
    fn account_here(self) -> Option<AccountInfo> {
        let here = self.page.read().account().cloned();
        here.and_then(|id| self.account(&id))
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
            Err(_) => tokio::time::sleep(Duration::from_secs(3)).await,
        }
    };
    let mut changed = ready.transfers.watch();
    let mut before = ready.transfers.list();
    loop {
        let now = ready.transfers.list();
        let was = |id: u64| before.iter().find(|one| one.id == id);
        for transfer in now.iter().filter(|one| one.status.is_over()) {
            // Those of a batch are told of together.
            let alone = !shared.places.peek().contains_key(&transfer.batch);
            if alone && was(transfer.id).is_none_or(|was| !was.status.is_over()) {
                ended(shared, transfer);
            }
        }
        for transfer in before.iter().filter(|one| one.status == Status::Open) {
            if !now.iter().any(|one| one.id == transfer.id) {
                closed(shared, &ready, transfer);
            }
        }
        before.clone_from(&now);
        shared.transfers.set(now);
        if changed.changed().await.is_err() {
            return;
        }
        // Every byte counts as a change; a few times a second is enough.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn ended(mut shared: Shared, transfer: &Transfer) {
    match &transfer.status {
        Status::Failed(Problem::NameTaken { .. }) if shared.question.peek().is_none() => {
            shared.ask(Question::Taken(transfer.id));
        }
        Status::Failed(problem) => {
            let text = format!("{}: {problem}", transfer.name);
            shared.problem.set(Some(text));
        }
        // A download changes nothing at the service.
        Status::Done if !matches!(transfer.job, Job::Download { .. }) => {
            shared.say(format!("{} is done.", transfer.name));
            shared.refresh();
        }
        _ => {}
    }
}

/// Asks what a batch needs to know, and tells when all of it is over.
fn follow_batches(mut shared: Shared) {
    let transfers = shared.transfers.read().clone();
    let is_free = shared.question.read().is_none();
    let places = shared.places.peek().clone();
    for (batch, place) in places {
        let those = || transfers.iter().filter(move |one| one.batch == batch);
        if those().next().is_none() {
            continue;
        }
        if let Some(taken) = those().find(|one| one.is_taken()) {
            if is_free {
                shared.ask(Question::Taken(taken.id));
                return;
            }
        } else if those().all(|one| one.status.is_over()) {
            shared.places.write().remove(&batch);
            shared.refresh();
            over(shared, &those().collect::<Vec<_>>(), &place);
        }
    }
}

fn over(mut shared: Shared, batch: &[&Transfer], place: &str) {
    let failed: Vec<String> = batch
        .iter()
        .filter_map(|one| match &one.status {
            Status::Failed(problem) => Some(format!("{}: {problem}", one.name)),
            _ => None,
        })
        .collect();
    if let Some(first) = failed.first() {
        let more = match failed.len() - 1 {
            0 => String::new(),
            more => format!(" And {more} more, see Transfers."),
        };
        shared.problem.set(Some(format!("{first}{more}")));
    }
    if batch.iter().any(|one| one.status == Status::Cancelled) {
        shared.say("Stopped. What had already arrived is kept.");
        return;
    }
    let done = batch.iter().filter(|one| one.status == Status::Done);
    let (left, done): (Vec<&&Transfer>, Vec<&&Transfer>) = done.partition(|one| one.left_out);
    let of = |those: &[&&Transfer]| {
        let what = hands::called(those.iter().map(|one| &*one.name));
        format!("{what} {}", if those.len() == 1 { "is" } else { "are" })
    };
    let mut said = Vec::new();
    if !done.is_empty() {
        let moved = if done.iter().all(|one| one.job.moves()) {
            "moved"
        } else {
            "copied"
        };
        said.push(format!("{} {moved} to {place}.", of(&done)));
    }
    if !left.is_empty() {
        said.push(format!("{} left out.", of(&left)));
    }
    said.extend(batch.iter().filter_map(|one| one.note.clone()));
    if !said.is_empty() {
        shared.say(said.join(" "));
    }
}

/// Tells once, and never again, what happens to a file that was closed.
fn closed(shared: Shared, ready: &Ready, transfer: &Transfer) {
    let told = ready.hub.folder().join("told-of-closing");
    if std::fs::File::create_new(told).is_ok() {
        shared.say(format!(
            "{} is closed, and its copy is deleted from this computer.",
            transfer.name
        ));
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
    use_effect(move || follow_batches(shared));
    let page = (shared.page)();
    let question = (shared.question)().map(|question| rsx! { Dialogs { question } });
    let wanted = match &page {
        Page::Search(text) => text.clone(),
        _ => String::new(),
    };
    rsx! {
        style { {include_str!("drive.css")} }
        DropZone {
        Frame {
            title: "Drive",
            place: page.place(),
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
            if shared.question.read().is_none() {
                Problems {}
            }
            Shown { page }
            if let Some((subject, at)) = (shared.menu)() {
                ItemMenu { key: "{subject.key()}", subject, at }
            }
        }
        }
        Notice {}
        Hands {}
    }
}

/// What went wrong. It is in the dialog while there is one.
#[component]
fn Problems() -> Element {
    let mut shared = Shared::use_it();
    let Some(problem) = (shared.problem)() else {
        return rsx! {};
    };
    let in_dialog = shared.question.read().is_some();
    rsx! {
        div { class: if in_dialog { "stack" } else { "page" }, role: "alert",
            Card { title: "That did not work", weight: Weight::Danger,
                p { "{problem}" }
                div { class: "buttons",
                    if !in_dialog && !shared.transfers.read().is_empty() {
                        Button { label: "Show transfers", onclick: move |()| shared.go(Page::Transfers) }
                    }
                    Button {
                        label: "Close",
                        about: "this message",
                        icon: Icon::Close,
                        onclick: move |()| shared.problem.set(None),
                    }
                }
            }
        }
    }
}

/// What went well, for a few seconds. Its place is always on the page, so that
/// screen readers read what comes there.
#[component]
fn Notice() -> Element {
    let mut shared = Shared::use_it();
    let said = shared.said.read().1.clone();
    rsx! {
        div {
            class: if shared.question.read().is_some() { "notice above" } else { "notice" },
            role: "status",
            if let Some(Said { text, offer }) = said {
                span { "{text}" }
                if let Some(offer) = offer {
                    button {
                        r#type: "button",
                        onclick: move |_| {
                            shared.said.write().1 = None;
                            match &offer {
                                Offer::PutBack(items) => menu::restore(shared, items),
                                Offer::MoveBack(items) => hands::move_back(shared, items),
                                Offer::Stop(batch, _) => {
                                    if let Some(ready) = shared.ready.peek().as_ref() {
                                        ready.transfers.stop_all(*batch);
                                    }
                                }
                            }
                        },
                        match &offer {
                            Offer::PutBack(_) | Offer::MoveBack(_) => "Undo",
                            Offer::Stop(_, true) => "Stop all",
                            Offer::Stop(_, false) => "Stop",
                        }
                    }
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
    if gone {
        return rsx! { ToAll {} };
    }
    let shown = match page {
        Page::All => rsx! { AllFiles { accounts } },
        Page::Transfers => rsx! { TransfersPage {} },
        Page::Settings => rsx! { Overview {} },
        Page::Computers(account) => rsx! { Computers { key: "{account}", account } },
        page => {
            let key = page.place();
            rsx! { Listing { key: "{key}", page } }
        }
    };
    // Keys count only inside something: without this, the page of another
    // account would keep showing the first one.
    rsx! { {shown} }
}

/// Goes to the first page.
#[component]
fn ToAll() -> Element {
    let shared = Shared::use_it();
    use_effect(move || shared.go(Page::All));
    rsx! {}
}

/// Every account, as a folder.
#[component]
fn AllFiles(accounts: Vec<AccountInfo>) -> Element {
    rsx! {
        section { class: "files", "aria-label": "All files",
            div { class: "bar", h2 { "All files" } }
            ul {
                for account in accounts {
                    li { key: "{account.id}", AccountRow { account } }
                }
            }
        }
    }
}

#[component]
fn AccountRow(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let id = account.id.clone();
    let storage = load::use_loaded({
        let id = id.clone();
        move |ready| {
            let id = id.clone();
            async move { ready.hub.files(&id).await?.storage().await }
        }
    });
    let used = match &*storage.read() {
        Some(Ok(storage)) => format!(
            "{} of {}",
            words::size(storage.used),
            words::size(storage.total)
        ),
        Some(Err(Problem::NoDrive)) => "Not set up yet".to_owned(),
        Some(Err(_)) => "Can't be reached".to_owned(),
        None => "…".to_owned(),
    };
    rsx! {
        button {
            class: "account",
            r#type: "button",
            "data-into": "{account.id}",
            "data-into-name": "{account.name}",
            ondrop: {
                let to = Target::top(&account);
                move |event| hands::dropped_on(shared, &event, to.clone())
            },
            "aria-label": "{account.name}, {account.service.name()}",
            onclick: move |_| shared.go(Page::Folder(id.clone(), None)),
            Picture { icon: Icon::Folder }
            span {
                strong { "{account.name}" }
                span { class: "quiet", "{about(&account)}" }
            }
            span { class: "quiet", "{used}" }
        }
    }
}

/// What goes under an account's name.
fn about(account: &AccountInfo) -> String {
    let about = account.subtitle();
    if account.state == State::Active {
        about
    } else {
        format!("{about}. Stopped")
    }
}

#[component]
fn NoAccounts() -> Element {
    rsx! {
        div { class: "page",
            h2 { "Your files in every account" }
            Card { title: "No accounts yet", weight: Weight::Strong,
                p { "Add an account in Connectivity, and its files appear here." }
                ManageAccounts { primary: true }
            }
        }
    }
}

/// Opens Connectivity, which is on the computer Drive runs on.
#[component]
fn ManageAccounts(#[props(default)] primary: bool) -> Element {
    let mut shared = Shared::use_it();
    if use_platform() == Platform::Web {
        return rsx! {
            p { class: "quiet", "Manage accounts in Connectivity." }
        };
    }
    rsx! {
        div { class: "buttons",
            Button {
                label: "Manage accounts",
                look: if primary { Look::Primary } else { Look::Plain },
                onclick: move |()| {
                    if let Err(error) = App::Accounts.open() {
                        shared.problem.set(Some(format!("Can't open Connectivity: {error}")));
                    }
                },
            }
        }
    }
}

/// The page at the service for what is shown here, if it is one service's.
fn website_here(shared: Shared) -> Option<String> {
    if let Some(folder) = &*shared.folder.read()
        && let Some(page) = load::web_page(shared, folder)
    {
        return Some(page);
    }
    let accounts = shared.accounts.read().clone();
    let here = shared.account_here().map(|account| account.service);
    let mut services: Vec<Service> = accounts.iter().map(|account| account.service).collect();
    services.dedup();
    let one = match services.as_slice() {
        [one] => Some(*one),
        _ => None,
    };
    Some(website(here.or(one)?).to_owned())
}

/// The buttons of the top bar.
#[component]
fn Actions() -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    rsx! {
        if !accounts.is_empty() {
                Button {
                    label: "Upload",
                    icon: Icon::Upload,
                    onclick: move |()| shared.ask(Question::Upload),
                }
                Button {
                    label: "New folder",
                    icon: Icon::Add,
                    onclick: move |()| shared.ask(Question::NewFolder),
                }
        }
        if let Some(href) = website_here(shared) {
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
    let here = page.account().cloned();
    rsx! {
        if !accounts.is_empty() {
            ul {
                {entry("All files", Page::All)}
                {entry("Recent", Page::Recent)}
                {entry("Shared", Page::Shared)}
                {entry("Trash", Page::Trash)}
            }
            h2 { "Accounts" }
            ul { "aria-label": "Accounts",
                for account in accounts {
                    SideEntry {
                        key: "{account.id}",
                        label: account.name.clone(),
                        service: about(&account),
                        current: here.as_ref() == Some(&account.id),
                        onclick: {
                            let id = account.id.clone();
                            move |()| shared.go(Page::Folder(id.clone(), None))
                        },
                        into: account.id.to_string(),
                        ondrop: {
                            let to = Target::top(&account);
                            move |event| hands::dropped_on(shared, &event, to.clone())
                        },
                    }
                }
            }
        }
        ul { class: "last",
            SideEntry {
                label: "Transfers",
                current: page == Page::Transfers,
                count: (running > 0).then_some(running),
                onclick: move |()| shared.go(Page::Transfers),
            }
        }
    }
}
