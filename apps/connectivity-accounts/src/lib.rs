//! Accounts: the one place to sign in, for every Connectivity app.
//!
//! The library is the background service ([`Service`]); the program adds the
//! window, the web page, the command line and the MCP server. Apps reach the
//! service with [`accounts_client`].

mod files;
mod hub;
mod notices;
mod registry;
mod secrets;
mod server;
pub mod setup;
pub mod words;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

pub use hub::{Config, Hub};
pub use secrets::Secrets;
pub use server::Server;

/// The app's ID on the desktop.
pub const APP_ID: &str = "io.github.magnusfladvad.connectivity.accounts";

/// Opens a page in the user's browser. False if there is no way to.
#[must_use]
pub fn open_in_browser(url: &str) -> bool {
    let opened = tokio::process::Command::new("xdg-open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn();
    match opened {
        Ok(mut child) => {
            tokio::spawn(async move { child.wait().await });
            true
        }
        Err(error) => {
            tracing::warn!(%error, "can't open the browser");
            false
        }
    }
}

/// The service in this process, for tests of any app that uses accounts:
///
/// ```no_run
/// # async fn example(proton: &str, folder: &std::path::Path) {
/// let service = connectivity_accounts::TestService::start(proton, folder);
/// let accounts = accounts_client::Accounts::at(service.socket(), accounts_client::App::Drive);
/// # }
/// ```
pub struct TestService {
    socket: PathBuf,
    task: tokio::task::JoinHandle<io::Result<()>>,
}

impl TestService {
    /// Starts a service with its files in `folder`, for the fake Proton at
    /// `proton`. Sign-ins are looked at every 20 ms, and no notices are shown.
    ///
    /// # Panics
    ///
    /// If the folder can't be used.
    #[must_use]
    pub fn start(proton: &str, folder: &std::path::Path) -> Self {
        let socket = folder.join("accounts.sock");
        let hub = Hub::open(Config {
            folder: folder.to_owned(),
            secrets: Secrets::Files(folder.join("secrets")),
            proton: proton.to_owned(),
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
    pub fn socket(&self) -> &std::path::Path {
        &self.socket
    }

    /// Ends the service and waits until its socket is free.
    pub async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
    }
}
