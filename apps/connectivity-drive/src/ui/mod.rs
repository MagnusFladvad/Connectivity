//! Drive's window. What every window does is in [`app_ui::window`].

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]
#![allow(
    clippy::large_types_passed_by_value,
    reason = "`Shared` is a handful of handles, and handlers need their own"
)]

mod accounts;
mod ask;
mod choosing;
mod detail;
mod dialogs;
mod going;
mod hands;
mod head;
#[cfg(test)]
mod layout;
mod listing;
mod load;
mod manage;
mod menu;
mod rows;
mod said;
mod send;
mod settings;
mod share;
mod transfers;
mod upload;

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::Arc;

use accounts_client::{AccountId, AccountInfo};
use app_ui::Program;
use app_ui::parts::{Button, Frame, Icon, Look, Search, SideEntry, letters};
use app_ui::window::{
    AccountsHeading, NoAccounts, OpenConnectivity, Shows, WentWrong, Window, signal,
};
use dioxus::prelude::*;

use self::accounts::{AllFiles, about};
use self::dialogs::{Dialogs, Question, Target};
use self::hands::{Clip, Hands};
use self::listing::Listing;
use self::manage::Computers;
use self::menu::{ItemMenu, Subject};
use self::said::{Offer, Offered, Said};
use self::settings::SettingsPage;
use self::transfers::TransfersPage;
use self::upload::DropZone;
use crate::{Backend, Chosen, Drive, Item, ItemId, Mount, MountState, Problem, Transfer, written};

/// The app, for its window.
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

/// What Drive's window shows.
struct DriveWindow;

impl Shows for DriveWindow {
    type Hub = Drive;
    type Page = Page;
    type Question = Question;

    fn is_passing(page: &Page) -> bool {
        matches!(page, Page::Search(_))
    }
}

/// What every part of the window shares: what every app has ([`Window`]), and
/// Drive's own.
#[derive(Clone, Copy)]
struct Shared {
    window: Window<DriveWindow>,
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
    /// What the upload dialog has.
    chosen: Signal<Vec<PathBuf>>,
    /// What the open menu is for, and where the pointer was.
    menu: Signal<Option<(Subject, menu::Pointer)>>,
    transfers: Signal<Vec<Transfer>>,
    /// What the user sorts by. Nothing: each page has an order of its own.
    order: Signal<Option<Order>>,
    tiles: Signal<bool>,
    /// The user's choices: download rules, mounts and columns.
    choices: Signal<Chosen>,
    /// How the mounts are doing.
    states: Signal<Vec<(Mount, MountState)>>,
    /// Counts up when a copy on this computer comes or goes.
    kept: Signal<u64>,
    /// What went well last and can be undone or stopped, and its number.
    offered: Signal<(u64, Option<(String, Offer)>)>,
}

impl Deref for Shared {
    type Target = Window<DriveWindow>;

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
            window: Window::new(Page::All),
            ticked: signal(Vec::new()),
            anchor: signal(None),
            shown: signal(Vec::new()),
            clip: signal(None),
            dragging: signal(Vec::new()),
            dragged: signal(Vec::new()),
            is_told_of_ctrl: signal(false),
            places: signal(HashMap::new()),
            folder: signal(None),
            chosen: signal(Vec::new()),
            menu: signal(None),
            transfers: signal(Vec::new()),
            order: signal(None),
            tiles: signal(false),
            choices: signal(Chosen::default()),
            states: signal(Vec::new()),
            kept: signal(0),
            offered: signal((0, None)),
        }
    }

    fn use_it() -> Self {
        use_context()
    }

    /// Does something, then reads again what is shown. Says `done`, or what
    /// went wrong.
    fn act<F>(self, done: impl Into<Said>, action: impl FnOnce(Arc<Drive>) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem>> + 'static,
    {
        self.withdraw();
        let done = done.into();
        self.window.act_and_say(move |drive| {
            let action = action(drive);
            async move {
                action.await?;
                if done.offer.is_some() {
                    self.say(done);
                    return Ok(String::new());
                }
                Ok(done.text)
            }
        });
    }

    /// Takes away what was said last.
    fn hush(self) {
        self.withdraw();
        self.window.hush();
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
        self.ticked.set(Vec::new());
        self.anchor.set(None);
        self.shown.set(Vec::new());
        self.folder.set(None);
        self.withdraw();
        self.window.go(page);
    }

    fn back(self) {
        let before = self.before.peek().clone();
        self.go(before);
    }

    fn ask(mut self, question: Question) {
        self.problem.set(None);
        self.window.ask(question);
    }

    fn account(self, id: &AccountId) -> Option<AccountInfo> {
        self.accounts.read().iter().find(|a| &a.id == id).cloned()
    }

    /// The account of this page, if it is one's.
    fn account_here(self) -> Option<AccountInfo> {
        let here = self.page.read().account().cloned();
        here.and_then(|id| self.account(&id))
    }

    /// The letters that stand for an account everywhere in the window.
    fn letters(self, id: &AccountId) -> String {
        let accounts = self.accounts.read();
        let names: Vec<&str> = accounts.iter().map(|account| &*account.name).collect();
        let at = accounts.iter().position(|account| &account.id == id);
        at.and_then(|at| letters(&names).get(at).cloned())
            .unwrap_or_default()
    }

    /// An account's name, with its service if another one has the same.
    fn called(self, account: &AccountInfo) -> String {
        let accounts = self.accounts.read();
        let same = accounts.iter().filter(|one| one.name == account.name);
        if same.count() > 1 {
            account.title()
        } else {
            account.name.clone()
        }
    }
}

/// Follows the user's choices, which another window may change too.
async fn follow_choices(mut shared: Shared, drive: Arc<Drive>) {
    let mut changed = drive.choices.watch();
    let show = async {
        loop {
            let chosen = changed.borrow_and_update().clone();
            if *shared.choices.peek() != chosen {
                shared.choices.set(chosen);
            }
            if changed.changed().await.is_err() {
                return;
            }
        }
    };
    futures_util::join!(drive.choices.follow(), show);
}

/// Follows which files are on this computer.
async fn follow_kept(mut shared: Shared, drive: Arc<Drive>) {
    let mut changed = drive.kept.watch();
    while changed.changed().await.is_ok() {
        shared.kept += 1;
    }
}

/// Follows how the mounts are doing.
async fn follow_mounts(mut shared: Shared, drive: Arc<Drive>) {
    let mut changed = drive.mounts.states();
    loop {
        shared.states.set(changed.borrow_and_update().clone());
        if changed.changed().await.is_err() {
            return;
        }
    }
}

#[component]
fn Root() -> Element {
    let shared = use_context_provider(Shared::new);
    let backend = use_context::<Backend>();
    shared.window.use_it(&backend);
    use_future(move || going::follow_transfers(backend.clone(), shared));
    use_effect(move || going::follow_batches(shared));
    use_resource(move || {
        let drive = shared.hub.read().clone();
        async move {
            if let Some(drive) = drive {
                futures_util::join!(
                    follow_choices(shared, Arc::clone(&drive)),
                    follow_mounts(shared, Arc::clone(&drive)),
                    follow_kept(shared, drive)
                );
            }
        }
    });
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
            icon: Icon::Folder,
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
            said: (shared.said)(),
            // In a dialog, it says so itself.
            if shared.question.read().is_none() {
                WentWrong { problem: shared.problem }
            }
            Shown { page }
            if let Some((subject, at)) = (shared.menu)() {
                ItemMenu { key: "{subject.key()}", subject, at }
            }
        }
        Offered {}
        }
        Hands {}
    }
}

/// The page itself.
#[component]
fn Shown(page: Page) -> Element {
    let shared = Shared::use_it();
    let accounts = shared.accounts.read().clone();
    if shared.hub.read().is_none() {
        return rsx! {
            div { class: "page", role: "status", p { "Starting…" } }
        };
    }
    if accounts.is_empty() && !matches!(page, Page::Transfers) {
        return rsx! { NoAccounts { app: "Drive", problem: shared.problem } };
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
        Page::Settings => rsx! { SettingsPage {} },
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

/// The buttons of the top bar.
#[component]
fn Actions() -> Element {
    let shared = Shared::use_it();
    let has_accounts = !shared.accounts.read().is_empty();
    rsx! {
        if has_accounts {
            Button {
                label: "Upload",
                look: Look::Primary,
                icon: Icon::Upload,
                onclick: move |()| shared.ask(Question::Upload),
            }
        }
        Button {
            label: "Settings",
            icon: Icon::Settings,
            current: *shared.page.read() == Page::Settings,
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
    // Those on their way, and those that wait for an answer.
    let transfers = shared.transfers.read();
    let open = transfers
        .iter()
        .filter(|one| !one.status.is_over() || one.is_taken())
        .count();
    let entry = |label: &str, icon: Icon, to: Page| {
        let current = page == to;
        rsx! {
            SideEntry { label, icon, current, onclick: move |()| shared.go(to.clone()) }
        }
    };
    let here = page.account().cloned();
    rsx! {
        ul {
            if !accounts.is_empty() {
                {entry("All files", Icon::Folder, Page::All)}
                {entry("Recent", Icon::Clock, Page::Recent)}
                {entry("Shared", Icon::Person, Page::Shared)}
                {entry("Trash", Icon::Trash, Page::Trash)}
            }
            SideEntry {
                label: "Transfers",
                icon: Icon::Move,
                current: page == Page::Transfers,
                count: (open > 0).then_some(open),
                onclick: move |()| shared.go(Page::Transfers),
            }
        }
        AccountsHeading { problem: shared.problem }
        ul { "aria-label": "Accounts",
            for account in accounts {
                SideEntry {
                    key: "{account.id}",
                    label: account.name.clone(),
                    mark: shared.letters(&account.id),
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
        OpenConnectivity { problem: shared.problem }
    }
}
