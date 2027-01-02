//! The apps' side of the socket.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use account_guard::{Answer, CallKind};
use serde::de::DeserializeOwned;
use tokio::io::BufReader;
use tokio::net::UnixStream;

use crate::program;
use crate::protocol::{BrowserLogin, History, Tokens};
use crate::{
    AccountId, AccountInfo, App, Ask, Failure, ProtonCredentials, Request, Service, SignIn,
    SignInState, Typed, read_line, socket_path, write_line,
};

/// How long a service that was just started gets to answer.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// The accounts, for one app. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Accounts {
    socket: PathBuf,
    app: App,
    may_start: bool,
}

/// An open connection.
pub(crate) struct Line {
    stream: BufReader<UnixStream>,
}

impl Line {
    pub(crate) async fn send(&mut self, message: &impl serde::Serialize) -> Result<(), Failure> {
        write_line(&mut self.stream, message).await.map_err(lost)
    }

    pub(crate) async fn receive<T: DeserializeOwned>(&mut self) -> Result<T, Failure> {
        read_line::<Result<T, Failure>>(&mut self.stream)
            .await
            .map_err(lost)?
            .ok_or_else(|| Failure::Unreachable("it hung up".to_owned()))?
    }
}

fn lost(error: impl std::fmt::Display) -> Failure {
    Failure::Unreachable(error.to_string())
}

impl Accounts {
    /// Reaches the service, starting it if it doesn't run. One that is left
    /// from before an update is replaced.
    pub async fn connect(app: App) -> Result<Self, Failure> {
        let accounts = Self {
            socket: socket_path(),
            app,
            may_start: true,
        };
        let line = accounts.line().await?;
        if program::end_outdated(line.stream.get_ref()).await {
            accounts.line().await?;
        }
        Ok(accounts)
    }

    /// Uses the service at `socket`, which must be running. For tests.
    #[must_use]
    pub fn at(socket: &Path, app: App) -> Self {
        Self {
            socket: socket.to_owned(),
            app,
            may_start: false,
        }
    }

    async fn line(&self) -> Result<Line, Failure> {
        let stream = match UnixStream::connect(&self.socket).await {
            Ok(stream) => stream,
            Err(_) if self.may_start => self.start().await?,
            Err(error) => return Err(lost(error)),
        };
        Ok(Line {
            stream: BufReader::new(stream),
        })
    }

    /// Starts the service and waits until it listens. If two apps do this at
    /// once, the second service sees the first and ends.
    async fn start(&self) -> Result<UnixStream, Failure> {
        let program = App::Accounts
            .find()
            .ok_or_else(|| lost("it is not installed"))?;
        tracing::info!(program = %program.display(), "starting the service");
        let mut child = tokio::process::Command::new(&program)
            .arg("service")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            // A group of its own, so Ctrl+C in this app doesn't end it.
            .process_group(0)
            .spawn()
            .map_err(|error| lost(format!("{}: {error}", program.display())))?;
        // Reaped when it ends, so it leaves no zombie behind.
        tokio::spawn(async move { child.wait().await });
        let started = tokio::time::Instant::now();
        loop {
            match UnixStream::connect(&self.socket).await {
                Ok(stream) => return Ok(stream),
                Err(error) if started.elapsed() > START_TIMEOUT => return Err(lost(error)),
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }

    pub(crate) async fn open(&self, request: Request) -> Result<Line, Failure> {
        let mut line = self.line().await?;
        let app = self.app;
        line.send(&Ask { app, request }).await?;
        Ok(line)
    }

    /// Sends a request and reads its one answer.
    pub(crate) async fn ask<T: DeserializeOwned>(&self, request: Request) -> Result<T, Failure> {
        self.open(request).await?.receive().await
    }

    /// The accounts this app may use, in the user's order.
    pub async fn list(&self) -> Result<Vec<AccountInfo>, Failure> {
        self.ask(Request::List).await
    }

    /// The accounts now, and again after every change.
    pub async fn watch(&self) -> Result<Watcher, Failure> {
        let line = self.open(Request::Watch).await?;
        Ok(Watcher { line })
    }

    pub(crate) async fn credentials(
        &self,
        account: &AccountId,
    ) -> Result<ProtonCredentials, Failure> {
        self.ask(Request::Credentials(account.clone())).await
    }

    pub(crate) async fn renew(
        &self,
        account: &AccountId,
        failed: Tokens,
    ) -> Result<Tokens, Failure> {
        let account = account.clone();
        self.ask(Request::Renew { account, failed }).await
    }

    pub(crate) async fn enter(
        &self,
        account: &AccountId,
        kind: CallKind,
        call: &str,
    ) -> Result<Line, Failure> {
        let mut line = self
            .open(Request::Enter {
                account: account.clone(),
                kind,
                call: call.to_owned(),
            })
            .await?;
        line.receive::<()>().await?;
        Ok(line)
    }

    /// Begins a sign-in. Open its page, then ask [`Accounts::sign_in_state`].
    pub async fn begin_sign_in(&self, service: Service) -> Result<SignIn, Failure> {
        self.ask(Request::BeginSignIn(service)).await
    }

    /// The logins to a service that the user has in a browser.
    pub async fn browser_logins(&self, service: Service) -> Result<Vec<BrowserLogin>, Failure> {
        self.ask(Request::BrowserLogins(service)).await
    }

    /// Adds the accounts of these logins, and returns their IDs.
    pub async fn import_logins(&self, ids: Vec<String>) -> Result<Vec<AccountId>, Failure> {
        self.ask(Request::ImportLogins(ids)).await
    }

    /// Signs in with the password, and returns the sign-in's ID. Then ask
    /// [`Accounts::sign_in_state`], and [answer](Accounts::answer_sign_in) what
    /// it needs.
    pub async fn sign_in_with_password(
        &self,
        service: Service,
        address: &str,
        password: Typed,
    ) -> Result<String, Failure> {
        let address = address.to_owned();
        self.ask(Request::SignInWithPassword {
            service,
            address,
            password,
        })
        .await
    }

    /// Gives a sign-in what it waits for.
    pub async fn answer_sign_in(&self, sign_in: &str, answer: Typed) -> Result<(), Failure> {
        let id = sign_in.to_owned();
        self.ask(Request::AnswerSignIn { id, answer }).await
    }

    /// How a sign-in goes. Asking costs no call to the service.
    pub async fn sign_in_state(&self, sign_in: &str) -> Result<SignInState, Failure> {
        self.ask(Request::SignInState(sign_in.to_owned())).await
    }

    /// Gives a sign-in up.
    pub async fn cancel_sign_in(&self, sign_in: &str) -> Result<(), Failure> {
        self.ask(Request::CancelSignIn(sign_in.to_owned())).await
    }

    /// Names an account.
    pub async fn set_name(&self, account: &AccountId, name: &str) -> Result<(), Failure> {
        self.ask(Request::SetName {
            account: account.clone(),
            name: name.to_owned(),
        })
        .await
    }

    /// Puts the accounts in this order.
    pub async fn set_order(&self, accounts: &[AccountId]) -> Result<(), Failure> {
        self.ask(Request::SetOrder(accounts.to_vec())).await
    }

    /// Lets an app use an account, or not.
    pub async fn set_access(
        &self,
        account: &AccountId,
        app: App,
        allowed: bool,
    ) -> Result<(), Failure> {
        self.ask(Request::SetAccess {
            account: account.clone(),
            app,
            allowed,
        })
        .await
    }

    /// Shows an account in combined views, or not.
    pub async fn set_combined(&self, account: &AccountId, on: bool) -> Result<(), Failure> {
        let account = account.clone();
        self.ask(Request::SetCombined { account, on }).await
    }

    /// Tells the user when an account stops, or not.
    pub async fn set_notify(&self, account: &AccountId, on: bool) -> Result<(), Failure> {
        let account = account.clone();
        self.ask(Request::SetNotify { account, on }).await
    }

    /// Stops an account until it's resumed.
    pub async fn pause(&self, account: &AccountId) -> Result<(), Failure> {
        self.ask(Request::Pause(account.clone())).await
    }

    /// Checks with one small call whether a paused account works again.
    pub async fn resume(&self, account: &AccountId) -> Result<(), Failure> {
        self.ask(Request::Resume(account.clone())).await
    }

    /// What happened to an account, oldest first.
    pub async fn history(&self, account: &AccountId) -> Result<History, Failure> {
        self.ask(Request::History(account.clone())).await
    }

    /// Reads an account's profile again.
    pub async fn refresh(&self, account: &AccountId) -> Result<(), Failure> {
        self.ask(Request::Refresh(account.clone())).await
    }

    /// Forgets an account and ends its session at the service. Returns whether
    /// the service confirmed the latter; if not, the user can end it there.
    pub async fn sign_out(&self, account: &AccountId) -> Result<bool, Failure> {
        self.ask(Request::SignOut(account.clone())).await
    }
}

/// The accounts, as they change.
pub struct Watcher {
    line: Line,
}

impl Watcher {
    /// Waits for the next list; the first comes at once.
    pub async fn next(&mut self) -> Result<Vec<AccountInfo>, Failure> {
        self.line.receive().await
    }
}

/// Tells the service how a call went, and waits until it knows.
pub(crate) async fn finish(mut line: Line, answer: &Answer) -> Result<(), Failure> {
    line.send(answer).await?;
    line.receive().await
}
