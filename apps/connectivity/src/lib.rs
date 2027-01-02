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
mod icloud;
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

/// For tests: no browser is read, and iCloud is not asked. The logins are the
/// made-up ones of [`TestService::add_browser_login`].
#[derive(Debug)]
struct MadeUpBrowsers(PathBuf);

#[async_trait::async_trait]
impl icloud::Browsers for MadeUpBrowsers {
    async fn logins(&self) -> Vec<browser_login::Login> {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        text.lines()
            .map(|address| browser_login::Login {
                browser: browser_login::Browser::Firefox,
                profile: None,
                cookies: vec![browser_login::Cookie::new(
                    icloud_auth::SIGNED_IN,
                    address.to_owned(),
                    "icloud.com",
                )],
            })
            .collect()
    }

    /// An address that starts with `ended` or `off` is such a login.
    async fn check(
        &self,
        cookies: &[browser_login::Cookie],
        _: std::sync::Arc<dyn account_guard::Gate>,
    ) -> Result<icloud::Looked, icloud_auth::Error> {
        let address = cookies.first().map_or("", |cookie| cookie.value());
        if address.starts_with("ended") {
            return Ok(icloud::Looked::Ended);
        }
        let signed = icloud::Signed {
            user: address.to_owned(),
            address: Some(address.to_owned()),
            name: None,
            used: 2_000_000_000,
            total: 5_000_000_000,
        };
        Ok(if address.starts_with("off") {
            icloud::Looked::WebAccessOff(signed)
        } else {
            icloud::Looked::Works(signed)
        })
    }
}

/// Where a test's made-up logins are.
const LOGINS: &str = "browser-logins";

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

    /// Makes up an iCloud login that a browser has, for the service in
    /// `folder` to find.
    ///
    /// # Panics
    ///
    /// If the folder can't be written to.
    pub fn add_browser_login(folder: &Path, address: &str) {
        let file = folder.join(LOGINS);
        let mut text = std::fs::read_to_string(&file).unwrap_or_default();
        text.push_str(address);
        text.push('\n');
        std::fs::write(file, text).expect("writes");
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
        let browsers = std::sync::Arc::new(MadeUpBrowsers(folder.join(LOGINS)));
        let hub = Hub::open_with(Self::config(folder), browsers).expect("the service opens");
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
