//! The socket: who may connect, and what each request does.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use account_guard::{Answer, CallKind};
use accounts_client::{App, Ask, BrowserLogin, Failure, Request, read_line, write_line};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::files;
use crate::hub::Hub;

/// How long a client gets to say what it wants.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How often an unused service looks whether it should end.
const IDLE_LOOK: Duration = Duration::from_secs(5);

type Client = BufReader<UnixStream>;

/// The service's socket, held for as long as it runs.
pub struct Server {
    listener: UnixListener,
    /// Kept open: the lock says that the service runs.
    _lock: File,
}

impl Server {
    /// Listens at `socket`. `None` if another service does already.
    pub fn bind(socket: &Path) -> io::Result<Option<Self>> {
        let folder = socket.parent().unwrap_or(Path::new("/"));
        files::private_folder(folder)?;
        let lock = File::create(socket.with_extension("lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
        // One left by a service that was killed: we hold the lock, so nobody
        // listens there.
        files::remove(socket)?;
        let listener = UnixListener::bind(socket)?;
        fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
        Ok(Some(Self {
            listener,
            _lock: lock,
        }))
    }

    /// Answers until nobody has been connected for `idle` (`None`: for ever).
    pub async fn run(self, hub: Arc<Hub>, idle: Option<Duration>) -> io::Result<()> {
        let connected = Arc::new(AtomicUsize::new(0));
        let mut quiet_since = tokio::time::Instant::now();
        let mut look = tokio::time::interval(IDLE_LOOK.min(idle.unwrap_or(IDLE_LOOK)));
        loop {
            tokio::select! {
                client = self.listener.accept() => {
                    let (stream, _) = client?;
                    if !is_this_user(&stream) {
                        tracing::warn!("another user tried to connect");
                        continue;
                    }
                    let hub = Arc::clone(&hub);
                    let here = Here::new(&connected);
                    tokio::spawn(async move {
                        if let Err(error) = serve(&hub, BufReader::new(stream)).await {
                            tracing::debug!(%error, "a connection ended early");
                        }
                        drop(here);
                    });
                    quiet_since = tokio::time::Instant::now();
                }
                _ = look.tick() => {
                    if connected.load(Ordering::Relaxed) > 0 || hub.is_signing_in() {
                        quiet_since = tokio::time::Instant::now();
                    } else if idle.is_some_and(|idle| quiet_since.elapsed() >= idle) {
                        tracing::info!("nobody uses the service: ending");
                        return Ok(());
                    }
                }
            }
        }
    }
}

/// Counts a connection while it's open.
struct Here(Arc<AtomicUsize>);

impl Here {
    fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(Arc::clone(count))
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn is_this_user(stream: &UnixStream) -> bool {
    stream
        .peer_cred()
        .is_ok_and(|peer| peer.uid() == nix::unistd::geteuid().as_raw())
}

async fn reply<T: Serialize>(client: &mut Client, answer: Result<T, Failure>) -> io::Result<()> {
    write_line(client, &answer).await
}

/// Resolves when the client hangs up (or says something it shouldn't).
async fn hung_up(client: &mut Client) {
    let _ = client.fill_buf().await;
}

async fn serve(hub: &Arc<Hub>, mut client: Client) -> io::Result<()> {
    let asked = tokio::time::timeout(REQUEST_TIMEOUT, read_line::<Ask>(&mut client)).await;
    let Ok(Some(Ask { app, request })) = asked.map_err(io::Error::other)? else {
        return Ok(());
    };
    match request {
        Request::List => reply(&mut client, Ok(hub.list(app))).await,
        Request::Watch => watch(hub, client, app).await,
        Request::Credentials(account) => {
            let answer = match hub.allow(app, &account) {
                Ok(()) => hub.credentials(app, &account).await,
                Err(failure) => Err(failure),
            };
            reply(&mut client, answer).await
        }
        Request::Renew { account, failed } => {
            let answer = match hub.allow(app, &account) {
                Ok(()) => hub.renew(&account, &failed).await,
                Err(failure) => Err(failure),
            };
            reply(&mut client, answer).await
        }
        Request::Enter {
            account,
            kind,
            call,
        } => {
            let leave = async {
                hub.allow(app, &account)?;
                if kind == CallKind::Check {
                    return Err(Failure::NotAllowed);
                }
                let service = hub.service_of(&account)?;
                Ok((service, hub.admit(&account, kind, &call).await?))
            };
            let leave = tokio::select! {
                leave = leave => leave,
                // The app gave up waiting: nothing was sent.
                () = hung_up(&mut client) => return Ok(()),
            };
            let (service, leave) = match leave {
                Ok(leave) => leave,
                Err(failure) => return reply::<()>(&mut client, Err(failure)).await,
            };
            reply(&mut client, Ok(())).await?;
            // If the app dies here, dropping the leave counts as no answer.
            if let Some(answer) = read_line::<Answer>(&mut client).await? {
                hub.settle(service, leave, &answer);
                reply(&mut client, Ok(())).await?;
            }
            Ok(())
        }
        request if app == App::Accounts => manage(hub, client, request).await,
        // Every app has this choice in its settings.
        Request::SetNotify { account, on } => {
            let answer = hub
                .allow(app, &account)
                .and_then(|()| hub.edit(&account, |record| record.notify = on));
            reply(&mut client, answer).await
        }
        _ => reply::<()>(&mut client, Err(Failure::NotAllowed)).await,
    }
}

async fn watch(hub: &Arc<Hub>, mut client: Client, app: App) -> io::Result<()> {
    let mut changed = hub.subscribe();
    let mut sent = None;
    loop {
        changed.mark_unchanged();
        let accounts = hub.list(app);
        // Sign-ins change too; the accounts may not have.
        if sent.as_ref() != Some(&accounts) {
            reply(&mut client, Ok(&accounts)).await?;
            sent = Some(accounts);
        }
        tokio::select! {
            change = changed.changed() => if change.is_err() { return Ok(()) },
            () = hung_up(&mut client) => return Ok(()),
        }
    }
}

/// What only Connectivity may ask.
async fn manage(hub: &Arc<Hub>, mut client: Client, request: Request) -> io::Result<()> {
    let client = &mut client;
    match request {
        Request::BeginSignIn(service) => reply(client, hub.begin_sign_in(service).await).await,
        Request::SignInWithPassword {
            service,
            address,
            password,
        } => {
            let begun = hub.sign_in_with_password(service, &address, password);
            reply(client, begun).await
        }
        Request::AnswerSignIn { id, answer } => {
            reply(client, hub.answer_sign_in(&id, answer)).await
        }
        Request::SignInState(id) => reply(client, hub.sign_in_state(&id)).await,
        Request::CancelSignIn(id) => {
            hub.cancel_sign_in(&id);
            reply(client, Ok(())).await
        }
        Request::SetName { account, name } => reply(client, hub.set_name(&account, &name)).await,
        Request::SetOrder(order) => reply(client, hub.set_order(&order)).await,
        Request::SetAccess {
            account,
            app,
            allowed,
        } => reply(client, hub.set_access(&account, app, allowed)).await,
        Request::SetCombined { account, on } => {
            reply(client, hub.edit(&account, |record| record.in_combined = on)).await
        }
        Request::SetNotify { account, on } => {
            reply(client, hub.edit(&account, |record| record.notify = on)).await
        }
        Request::Pause(account) => reply(client, hub.pause(&account)).await,
        Request::Resume(account) => reply(client, hub.resume(&account).await).await,
        Request::History(account) => reply(client, hub.history(&account)).await,
        Request::Refresh(account) => reply(client, hub.refresh(&account).await).await,
        Request::SignOut(account) => reply(client, hub.sign_out(&account).await).await,
        // Stand-ins: browsers are not read yet.
        Request::BrowserLogins(_) => reply(client, Ok(Vec::<BrowserLogin>::new())).await,
        Request::ImportLogins(_) => reply::<()>(client, Err(Failure::Gone)).await,
        // Answered in `serve`.
        Request::List
        | Request::Watch
        | Request::Credentials(_)
        | Request::Renew { .. }
        | Request::Enter { .. } => Ok(()),
    }
}
