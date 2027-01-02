//! Connectivity: the place to open the other apps from, and the one place to
//! sign in.
//!
//! The background service is [`Server`], and apps reach it with
//! [`accounts_client`]. The window ([`ui`]) and the MCP server ([`mcp`]) reach it
//! the same way.

mod backend;
pub mod claude;
mod files;
mod hub;
pub mod mcp;
mod notices;
mod proton;
mod registry;
mod secrets;
mod server;
pub mod service;
mod services;
pub mod setup;
pub mod ui;
pub mod words;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use accounts_client::{AccountId, Way};
use proton_api::Session;

use registry::{Record, Registry};

pub use backend::{Backend, Desk};
pub use hub::{Config, Hub};
pub use secrets::Secrets;
pub use server::Server;

/// The app's ID on the desktop.
pub const APP_ID: &str = "io.github.magnusfladvad.connectivity";

/// How desktops show the app.
pub const ENTRY: app_ui::package::Entry = app_ui::package::Entry {
    id: APP_ID,
    name: "Connectivity",
    comment: "Your apps, and the accounts they use",
    program: "connectivity",
    categories: "Settings;",
    keywords: "account;accounts;sign in;login;proton;",
    icon: include_str!("icon.svg"),
};

/// An address of this computer where nothing listens.
const NOWHERE: &str = "http://127.0.0.1:9/";

/// The service in this process, for tests of any app that uses accounts. It
/// can't reach Proton: calls fail as they do offline.
///
/// ```no_run
/// # async fn example(folder: &std::path::Path) {
/// connectivity::TestService::add_account(folder, "someone@example.org").await;
/// let service = connectivity::TestService::start(folder);
/// let accounts = accounts_client::Accounts::at(service.socket(), accounts_client::App::Drive);
/// # }
/// ```
pub struct TestService {
    socket: PathBuf,
    task: tokio::task::JoinHandle<io::Result<()>>,
}

impl TestService {
    /// Stores an account that is signed in for every app, with made-up secrets.
    /// Do this before the service starts.
    ///
    /// # Panics
    ///
    /// If the folder can't be used.
    pub async fn add_account(folder: &Path, address: &str) -> AccountId {
        Self::add_account_with(folder, address, Way::ALL).await
    }

    /// The same, for an account that is signed in only in some ways.
    ///
    /// # Panics
    ///
    /// If the folder can't be used.
    pub async fn add_account_with(folder: &Path, address: &str, ways: &[Way]) -> AccountId {
        let id = AccountId(format!("test-{address}"));
        let mut secret = secrets::Secret::default();
        for &way in ways {
            let session = Session {
                uid: format!("made-up-uid-{way:?}"),
                access_token: "made-up-access".to_owned(),
                refresh_token: "made-up-refresh".to_owned(),
            };
            secret.set_session(way, Some(session));
        }
        Secrets::Files(folder.join("secrets"))
            .save(&id, &secret)
            .await
            .expect("the secret is stored");
        let mut registry = Registry::load(folder).expect("the list can be read");
        registry.accounts.push(Record {
            id: id.clone(),
            service: accounts_client::Service::Proton,
            user: address.to_owned(),
            name: address.to_owned(),
            email: address.to_owned(),
            profile: accounts_client::Profile {
                display_name: String::new(),
                used_space: 1_500_000_000,
                max_space: 5_000_000_000,
            },
            ways: ways.to_vec(),
            signed_in_at: 1_760_000_000,
            in_combined: true,
            apps: accounts_client::App::USERS.to_vec(),
            notify: true,
            guard: account_guard::Saved::default(),
        });
        registry.save(folder).expect("the list is stored");
        id
    }

    /// How a service with its files in `folder` is set up.
    pub(crate) fn config(folder: &Path) -> Config {
        Config {
            folder: folder.to_owned(),
            secrets: Secrets::Files(folder.join("secrets")),
            proton: NOWHERE.to_owned(),
            proton_mail: NOWHERE.to_owned(),
            sign_in_poll: Duration::from_millis(20),
            notices: false,
        }
    }

    /// Starts a service with its files in `folder`. No notices are shown.
    ///
    /// # Panics
    ///
    /// If the folder can't be used.
    #[must_use]
    pub fn start(folder: &Path) -> Self {
        let socket = folder.join("accounts.sock");
        let hub = Hub::open(Self::config(folder)).expect("the service opens");
        let server = Server::bind(&socket)
            .expect("the socket can be made")
            .expect("no other service uses the folder");
        Self {
            socket,
            task: tokio::spawn(server.run(hub, None)),
        }
    }

    /// The socket, for [`accounts_client::Accounts::at`].
    #[must_use]
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Ends the service and waits until its socket is free.
    pub async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
    }
}
