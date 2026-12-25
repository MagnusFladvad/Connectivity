//! The window, which is also the web page (docs/sketches, mail-1 to -10).

#![allow(
    unused_qualifications,
    reason = "every handler in `rsx!` expands to one"
)]
#![allow(
    clippy::large_types_passed_by_value,
    reason = "`Shared` is a handful of handles, and handlers need their own"
)]

mod browser;
mod compose;
mod dialogs;
mod listing;
mod newsletters;
mod reading;
mod search;
mod settings;
mod settings_dialogs;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, App, Service};
use app_ui::parts::{
    Announcement, Button, Card, Frame, Icon, LinkButton, Look, Search, SideEntry, Weight,
};
use app_ui::{Platform, Program, use_platform};
use dioxus::prelude::*;

use self::compose::{Compose, Writing};
use self::dialogs::{Dialogs, Question};
use self::listing::Listing;
use self::newsletters::Newsletters;
use self::search::SearchForm;
use self::settings::SettingsPage;
use crate::{Backend, Folder, FolderId, Kind, Mail, Problem, Query, Ready, Role, Where, written};

/// How often the app asks whether there is new mail.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

/// The app, for a window or a browser.
#[must_use]
pub fn program(backend: Backend) -> Program {
    Program::new("Mail", crate::APP_ID, Root).with(backend)
}

/// A mail with its account.
#[derive(Clone, Debug, PartialEq)]
struct Here {
    account: AccountInfo,
    mail: Mail,
}

impl Here {
    fn key(&self) -> String {
        written(&self.account.id, &self.mail.id)
    }
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    /// The folder of this kind in all accounts.
    All(Role),
    /// A folder or label of an account, with its name.
    In(AccountId, Where, String),
    /// What a search found: in one account, or in all.
    Found(Option<AccountId>, Query),
    /// The form for a search.
    Search,
    /// The newsletters of all accounts.
    Newsletters,
    /// The draft that is open.
    Write,
    /// The settings of an account.
    Settings(AccountId),
}

impl Page {
    /// The account it belongs to, if only one.
    fn account(&self) -> Option<&AccountId> {
        match self {
            Self::In(id, ..) | Self::Settings(id) => Some(id),
            Self::Found(id, _) => id.as_ref(),
            _ => None,
        }
    }

    /// Its name.
    fn name(&self) -> String {
        match self {
            Self::All(Role::Inbox) => "All inboxes".to_owned(),
            Self::All(Role::Starred) => "All starred and flagged".to_owned(),
            Self::All(role) => format!("All {}", role.name().to_lowercase()),
            Self::In(_, _, name) => name.clone(),
            Self::Found(..) => "Search results".to_owned(),
            Self::Search => "Search".to_owned(),
            Self::Newsletters => "Newsletters".to_owned(),
            Self::Write => "New message".to_owned(),
            Self::Settings(_) => "Settings".to_owned(),
        }
    }

    /// Whether what is there can be deleted for good.
    fn deletes_for_good(&self) -> bool {
        let role = match self {
            Self::All(role) | Self::In(_, Where::Role(role), _) => Some(role),
            _ => None,
        };
        role.is_some_and(|role| role.deletes_for_good())
    }
}

/// What the user narrows a list down to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a choice of its own")]
struct Narrowed {
    account: Option<AccountId>,
    unread: bool,
    files: bool,
    starred: bool,
    oldest_first: bool,
}

/// A mail that was just sent and can still be stopped.
#[derive(Clone, Debug, PartialEq)]
struct JustSent {
    account: AccountInfo,
    mail: crate::MailId,
    /// Whether it can still be stopped.
    undo: bool,
    later: bool,
}

/// What every part of the window shares. It belongs to the whole program: an
/// action outlives the dialog that started it.
#[derive(Clone, Copy)]
struct Shared {
    ready: Signal<Option<Ready>>,
    /// The accounts, kept current.
    accounts: Signal<Vec<AccountInfo>>,
    /// The folders of each account, as read last.
    folders: Signal<Vec<(AccountId, Vec<Folder>)>>,
    page: Signal<Page>,
    /// The page before, to go back to.
    before: Signal<Page>,
    /// The mail that is open.
    open: Signal<Option<Here>>,
    /// The mails the user ticked on this page.
    picked: Signal<Vec<Here>>,
    /// The mails listed now, to go to the next from the one that is open.
    listed: Signal<Vec<Here>>,
    narrowed: Signal<Narrowed>,
    question: Signal<Option<Question>>,
    /// The draft that is open.
    writing: Signal<Option<Writing>>,
    sent: Signal<Option<JustSent>>,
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
            folders: signal(Vec::new()),
            page: signal(Page::All(Role::Inbox)),
            before: signal(Page::All(Role::Inbox)),
            open: signal(None),
            picked: signal(Vec::new()),
            listed: signal(Vec::new()),
            narrowed: signal(Narrowed::default()),
            question: signal(None),
            writing: signal(None),
            sent: signal(None),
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
        if !matches!(now, Page::Write | Page::Found(..)) {
            self.before.set(now);
        }
        self.open.set(None);
        self.picked.set(Vec::new());
        self.listed.set(Vec::new());
        self.narrowed.set(Narrowed::default());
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

    fn close(mut self) {
        self.question.set(None);
    }

    fn say(mut self, text: impl Into<String>) {
        self.said.set(text.into());
    }

    #[expect(clippy::needless_pass_by_value, reason = "it is the last use of it")]
    fn fail(mut self, problem: impl ToString) {
        self.problem.set(Some(problem.to_string()));
    }

    fn account(self, id: &AccountId) -> Option<AccountInfo> {
        self.accounts.read().iter().find(|a| &a.id == id).cloned()
    }

    fn default_account(self) -> Option<AccountInfo> {
        let accounts = self.accounts.read();
        let default = accounts.iter().find(|a| a.is_default(App::Mail));
        default.or(accounts.first()).cloned()
    }

    /// The account that this page is about.
    fn account_here(self) -> Option<AccountInfo> {
        let open = self.open.read().as_ref().map(|here| here.account.clone());
        let here = self.page.read().account().cloned();
        open.or_else(|| here.and_then(|id| self.account(&id)))
            .or_else(|| self.default_account())
    }

    /// The folders of an account, as read last.
    fn folders_of(self, id: &AccountId) -> Vec<Folder> {
        let folders = self.folders.read();
        let found = folders.iter().find(|(of, _)| of == id);
        found.map(|(_, all)| all.clone()).unwrap_or_default()
    }

    /// Starts writing.
    fn write(mut self, writing: Writing) {
        // What was open is saved by its own page when it closes.
        self.writing.set(Some(writing));
        self.go(Page::Write);
    }
}

/// Reads something now, and again after every change. What was read last stays
/// until the new answer is there.
fn use_loaded<T: 'static, F>(read: impl Fn(Ready) -> F + 'static) -> Resource<Result<T, Problem>>
where
    F: Future<Output = Result<T, Problem>> + 'static,
{
    let shared = Shared::use_it();
    use_resource(move || {
        let _ = shared.changes.read();
        let ready = shared.ready.read().clone();
        let answer = ready.map(&read);
        async move {
            match answer {
                Some(answer) => answer.await,
                None => std::future::pending().await,
            }
        }
    })
}

/// The service's own page for mail.
fn website(service: Service) -> &'static str {
    match service {
        Service::Proton => "https://mail.proton.me/",
    }
}

/// Keeps the accounts current. If the service ends, it's started again.
async fn follow_accounts(backend: Backend, mut shared: Shared) {
    loop {
        let watched = async {
            let ready = backend.ready().await?;
            let mut watcher = ready.hub.accounts_client().watch().await?;
            shared.ready.set(Some(ready.clone()));
            shared.problem.set(None);
            loop {
                let accounts = watcher.next().await?;
                shared.accounts.set(accounts);
                ready.hub.forget_gone().await?;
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

/// Asks from time to time whether something changed.
async fn follow_mail(shared: Shared) {
    loop {
        let ready = shared.ready.peek().clone();
        let changed = match ready {
            Some(ready) => ready.hub.changed().await,
            None => Ok(false),
        };
        // What is shown tells about accounts that don't answer.
        if matches!(changed, Ok(true)) {
            shared.refresh();
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Reads the folders of every account, for the side and the menus.
async fn read_folders(ready: Ready, mut shared: Shared) {
    let accounts = shared.accounts.peek().clone();
    let read = accounts.into_iter().map(|account| {
        let hub = ready.hub.clone();
        async move {
            let read = async { hub.mail(&account.id).await?.folders().await }.await;
            (account.id, read)
        }
    });
    let mut now = shared.folders.peek().clone();
    now.retain(|(id, _)| shared.accounts.peek().iter().any(|a| &a.id == id));
    for (id, answer) in futures_util::future::join_all(read).await {
        // After a failure the old ones stay; the list says what is wrong.
        if let Ok(folders) = answer {
            match now.iter_mut().find(|(of, _)| *of == id) {
                Some(known) => known.1 = folders,
                None => now.push((id, folders)),
            }
        }
    }
    if *shared.folders.peek() != now {
        shared.folders.set(now);
    }
}

#[component]
fn Root() -> Element {
    let shared = use_context_provider(Shared::new);
    let backend = use_context::<Backend>();
    use_future(move || follow_accounts(backend.clone(), shared));
    use_future(move || follow_mail(shared));
    use_resource(move || {
        let _ = shared.changes.read();
        let _ = shared.accounts.read();
        let ready = shared.ready.read().clone();
        async move {
            if let Some(ready) = ready {
                read_folders(ready, shared).await;
            }
        }
    });
    let page = (shared.page)();
    let question = (shared.question)().map(|question| rsx! { Dialogs { question } });
    let wanted = match &page {
        Page::Found(_, query) => query.words.clone().unwrap_or_default(),
        _ => String::new(),
    };
    rsx! {
        style { {include_str!("mail.css")} }
        Frame {
            title: "Mail",
            search: rsx! {
                Search {
                    label: "Search mail in all accounts",
                    value: wanted,
                    oninput: move |text: String| {
                        if text.trim().is_empty() {
                            shared.back();
                        } else {
                            shared.go(Page::Found(None, Query {
                                words: Some(text),
                                ..Query::role(Role::All)
                            }));
                        }
                    },
                }
            },
            actions: rsx! { Actions {} },
            side: rsx! { Side {} },
            dialog: question,
            Announcement { text: (shared.said)() }
            if let Some(sent) = (shared.sent)() {
                SentNotice { sent }
            }
            if let Some(problem) = (shared.problem)() {
                ProblemCard { problem }
            }
            Shown { page }
        }
    }
}

/// Says that a mail was sent, and lets the user stop it for a few seconds.
#[component]
fn SentNotice(sent: JustSent) -> Element {
    let mut shared = Shared::use_it();
    let text = if sent.later {
        format!("The message will be sent later from {}.", sent.account.name)
    } else {
        format!("Message sent from {}.", sent.account.name)
    };
    rsx! {
        div { class: "notice", role: "status",
            p { "{text}" }
            if sent.undo {
                Button {
                    label: "Undo",
                    onclick: move |()| {
                        let sent = sent.clone();
                        shared.sent.set(None);
                        shared.act("The message is a draft again.", async move |ready| {
                            ready.hub.mail(&sent.account.id).await?.undo_send(&sent.mail).await
                        });
                    },
                }
            }
            Button { label: "Close", icon: Icon::Close, icon_only: true, look: Look::Bare, onclick: move |()| shared.sent.set(None) }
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
                    if let Some(service) = service {
                        LinkButton { label: "Open in browser", href: website(service) }
                    }
                    Button {
                        label: "Copy details",
                        icon: Icon::Copy,
                        onclick: {
                            let problem = problem.clone();
                            move |()| browser::copy(shared, &problem, "The details are copied.")
                        },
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
    if accounts.is_empty() {
        return rsx! { NoAccounts {} };
    }
    // An account that is gone takes its pages with it.
    let gone = page
        .account()
        .is_some_and(|id| !accounts.iter().any(|a| &a.id == id));
    if gone || (page == Page::Write && shared.writing.read().is_none()) {
        return rsx! { ToInbox {} };
    }
    let shown = match page {
        Page::Search => rsx! { SearchForm {} },
        Page::Newsletters => rsx! { Newsletters {} },
        Page::Settings(account) => rsx! { SettingsPage { key: "{account}", account } },
        Page::Write => {
            let key = shared.writing.read().as_ref().map(|writing| writing.number);
            rsx! { Compose { key: "{key:?}" } }
        }
        page => {
            // Typing goes on in the same page.
            let key = match &page {
                Page::Found(..) => "found".to_owned(),
                page => format!("{page:?}"),
            };
            rsx! { Listing { key: "{key}", page } }
        }
    };
    // Keys count only for what is inside something.
    rsx! {
        {shown}
    }
}

#[component]
fn ToInbox() -> Element {
    let shared = Shared::use_it();
    use_effect(move || shared.go(Page::All(Role::Inbox)));
    rsx! {}
}

#[component]
fn NoAccounts() -> Element {
    rsx! {
        div { class: "page",
            h2 { "Your mail in every account" }
            Card { title: "No accounts yet", weight: Weight::Strong,
                p { "Add an account in the Accounts app, or let Mail use one that is there. Its mail appears here." }
                ManageAccounts { primary: true }
            }
        }
    }
}

/// Opens the Accounts app, which is on the computer Mail runs on.
#[component]
fn ManageAccounts(#[props(default)] primary: bool) -> Element {
    let shared = Shared::use_it();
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
                        shared.fail(format!("Can't open Accounts: {error}"));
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
    let account = shared.account_here();
    let open = shared.open.read().clone();
    let href = open
        .and_then(|here| {
            let ready = shared.ready.peek().clone()?;
            ready.hub.web_page(&here.account.id, &here.mail)
        })
        .or_else(|| Some(website(account.as_ref()?.service).to_owned()));
    rsx! {
        if account.is_some() {
            Button {
                label: "New message",
                look: Look::Primary,
                icon: Icon::Add,
                onclick: move |()| compose::start_new(shared, None),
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
        if let Some(account) = account {
            Button {
                label: "Settings",
                icon: Icon::Settings,
                onclick: move |()| shared.go(Page::Settings(account.id.clone())),
            }
        }
    }
}

/// How many unread mails an account has in its inbox.
fn unread(folders: &[Folder]) -> usize {
    let inbox = folders
        .iter()
        .find(|folder| folder.kind == Kind::Fixed(Role::Inbox));
    inbox.map_or(0, |folder| folder.unread)
}

/// The places of one account, as entries of the side.
#[component]
fn Places(account: AccountInfo) -> Element {
    let shared = Shared::use_it();
    let page = (shared.page)();
    let folders = shared.folders_of(&account.id);
    let entry = |label: String, place: Where, count: usize| {
        let to = Page::In(
            account.id.clone(),
            place.clone(),
            format!("{label}, {}", account.name),
        );
        let current = matches!(&page, Page::In(id, at, _) if *id == account.id && *at == place);
        rsx! {
            SideEntry {
                key: "{label}",
                label,
                current,
                count: (count > 0).then_some(count),
                onclick: move |()| shared.go(to.clone()),
            }
        }
    };
    let unread_in = |role: Role| {
        let known = folders.iter().find(|f| f.kind == Kind::Fixed(role));
        match role {
            Role::Inbox => known.map_or(0, |folder| folder.unread),
            // Everything there still waits for the user.
            Role::Drafts | Role::Scheduled => known.map_or(0, |folder| folder.total),
            _ => 0,
        }
    };
    let place = |id: &FolderId| Where::Folder(id.clone());
    rsx! {
        for (role , name) in Role::ALL {
            {entry(name.to_owned(), Where::Role(role), unread_in(role))}
        }
        for folder in folders.iter().filter(|f| f.kind == Kind::Category && f.total > 0) {
            {entry(format!("Category: {}", folder.name), place(&folder.id), folder.unread)}
        }
        for folder in folders.iter().filter(|folder| folder.kind == Kind::Folder) {
            {entry(format!("Folder: {}", folder.name), place(&folder.id), folder.unread)}
        }
        for folder in folders.iter().filter(|folder| folder.kind == Kind::Label) {
            {entry(format!("Label: {}", folder.name), place(&folder.id), folder.unread)}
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
    let count = |account: &AccountInfo| unread(&shared.folders_of(&account.id));
    let together = accounts.iter().filter(|account| account.in_combined);
    let all: usize = together.map(count).sum();
    let entry = |to: Page, count: usize| {
        let current = page == to;
        rsx! {
            SideEntry {
                label: to.name(),
                current,
                count: (count > 0).then_some(count),
                onclick: move |()| shared.go(to.clone()),
            }
        }
    };
    let others: Vec<AccountInfo> = accounts
        .iter()
        .filter(|account| default.as_ref().is_none_or(|d| d.id != account.id))
        .cloned()
        .collect();
    let written = shared.writing.read().as_ref().map(Writing::title);
    rsx! {
        if let Some(default) = default {
            ul {
                if let Some(written) = written {
                    SideEntry {
                        label: "Writing: {written}",
                        icon: Icon::Edit,
                        current: page == Page::Write,
                        onclick: move |()| shared.go(Page::Write),
                    }
                }
                {entry(Page::All(Role::Inbox), all)}
                {entry(Page::All(Role::Starred), 0)}
                {entry(Page::All(Role::Drafts), 0)}
                {entry(Page::All(Role::Sent), 0)}
                {entry(Page::Newsletters, 0)}
                {entry(Page::Search, 0)}
            }
            h2 { "{default.name}" }
            ul { "aria-label": "{default.name}", Places { account: default.clone() } }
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
                            if count(&account) > 0 {
                                strong { "{count(&account)}" }
                            }
                        }
                        if opened.read().contains(&account.id) {
                            ul { class: "indent", "aria-label": "{account.name}", Places { account: account.clone() } }
                        }
                    }
                }
            }
        }
        div { class: "last", ManageAccounts {} }
    }
}
