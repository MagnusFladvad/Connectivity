//! Accounts: the one place to sign in, for every Connectivity app.
//!
//! The library is the background service ([`Service`]); the program adds the
//! window, the web page, the command line and the MCP server. Apps reach the
//! service with [`accounts_client`].

mod files;
mod hub;
pub mod mcp;
mod notices;
mod registry;
mod secrets;
mod server;
pub mod setup;
pub mod ui;
pub mod words;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use accounts_client::AccountId;
use proton_api::Session;
use proton_auth::KeyPassphrases;

use registry::{Record, Registry};

pub use hub::{Config, Hub};
pub use secrets::Secrets;
pub use server::Server;

/// The app's ID on the desktop.
pub const APP_ID: &str = "io.github.magnusfladvad.connectivity.accounts";

/// How desktops show Accounts.
pub const ENTRY: app_ui::package::Entry = app_ui::package::Entry {
    id: APP_ID,
    name: "Connectivity Accounts",
    comment: "Sign in once, for every Connectivity app",
    program: "connectivity-accounts",
    categories: "Settings;",
    keywords: "account;sign in;login;proton;",
    icon: include_str!("icon.svg"),
};

/// An address of this computer where nothing listens.
const NOWHERE: &str = "http://127.0.0.1:9/";

/// The service in this process, for tests of any app that uses accounts. It
/// can't reach Proton: calls fail as they do offline.
///
/// ```no_run
/// # async fn example(folder: &std::path::Path) {
/// connectivity_accounts::TestService::add_account(folder, "someone@example.org").await;
/// let service = connectivity_accounts::TestService::start(folder);
/// let accounts = accounts_client::Accounts::at(service.socket(), accounts_client::App::Drive);
/// # }
/// ```
pub struct TestService {
    socket: PathBuf,
    task: tokio::task::JoinHandle<io::Result<()>>,
}

impl TestService {
    /// Stores an account that is signed in, with made-up secrets. Do this
    /// before the service starts.
    ///
    /// # Panics
    ///
    /// If the folder can't be used.
    pub async fn add_account(folder: &Path, address: &str) -> AccountId {
        let id = AccountId(format!("test-{address}"));
        let secret = secrets::Secret {
            session: Session {
                uid: "made-up-uid".to_owned(),
                access_token: "made-up-access".to_owned(),
                refresh_token: "made-up-refresh".to_owned(),
            },
            key_passphrases: KeyPassphrases::default(),
        };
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
            signed_in_at: 1_760_000_000,
            in_combined: true,
            apps: accounts_client::App::USERS.to_vec(),
            notify: true,
            guard: account_guard::Saved::default(),
        });
        registry.save(folder).expect("the list is stored");
        id
    }

    /// Starts a service with its files in `folder`. No notices are shown.
    ///
    /// # Panics
    ///
    /// If the folder can't be used.
    #[must_use]
    pub fn start(folder: &Path) -> Self {
        let socket = folder.join("accounts.sock");
        let hub = Hub::open(Config {
            folder: folder.to_owned(),
            secrets: Secrets::Files(folder.join("secrets")),
            proton: NOWHERE.to_owned(),
            sign_in_poll: Duration::from_millis(20),
            notices: false,
        })
        .expect("the service opens");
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
