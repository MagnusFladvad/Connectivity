//! The service's state: the accounts, their guards and their sign-ins.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use account_guard::{
    Answer, CallKind, Event, Gate, Guard, Keeper, Leave, Limits, Pass, Reason, Refusal, Saved,
    Sign, State, call_label,
};
use accounts_client::{
    AccountId, AccountInfo, App, Failure, Profile, ProtonCredentials, Service, SignIn, SignInState,
    Tokens, Typed, Way, proton_client,
};
use async_trait::async_trait;
use proton_api::{Address, ApiClient, ApiError, Session, SessionSaver, User};
use proton_auth::{BrowserLogin, KeyPassphrases, SIGN_IN_TIMEOUT};
use tokio::sync::{mpsc, watch};

use crate::icloud::{Browsers, Shown, ThisComputer};
use crate::notices;
use crate::proton::{self, PasswordUser};
use crate::registry::{Record, Registry};
use crate::secrets::{Secret, Secrets};

/// The longest name the user may give an account.
const LONGEST_NAME: usize = 80;

/// How long after asking for a smaller session it is not asked for again: if the
/// service refuses, or keeps ending it, asking on would look like an attack.
const SMALLER_PAUSE: Duration = Duration::from_hours(1);

/// How the service is set up.
#[derive(Clone, Debug)]
pub struct Config {
    /// Its folder for the list of accounts.
    pub folder: PathBuf,
    /// Where the secrets are.
    pub secrets: Secrets,
    /// Where Proton is.
    pub proton: String,
    /// Where it is for sessions made with the password.
    pub proton_mail: String,
    /// How often to ask whether a sign-in was approved.
    pub sign_in_poll: Duration,
    /// Whether to show notices on the desktop.
    pub notices: bool,
}

/// What an account needs to run, made when it's first used.
struct Ready {
    secret: Secret,
    clients: BTreeMap<Way, Arc<ApiClient>>,
}

/// An account while the service runs.
pub(crate) struct Live {
    pub(crate) keeper: Arc<Keeper>,
    /// Held while its secret is read or stored, so that no session is lost.
    ready: tokio::sync::Mutex<Option<Ready>>,
    /// When a smaller session was last asked for. Held meanwhile, so that
    /// there is one try at a time.
    smaller_asked: tokio::sync::Mutex<Option<tokio::time::Instant>>,
}

struct Pending {
    state: SignInState,
    end: End,
}

/// How to give a sign-in up.
enum End {
    /// Nothing is left behind if the task just stops.
    Stop(tokio::task::AbortHandle),
    /// The task waits for the user here. When this is dropped it ends the
    /// session that it may have.
    Hang(mpsc::Sender<Typed>),
}

impl Drop for End {
    fn drop(&mut self) {
        if let Self::Stop(task) = self {
            task.abort();
        }
    }
}

/// The service's state.
pub struct Hub {
    pub(crate) config: Config,
    /// The browsers whose logins can be imported, and iCloud.
    pub(crate) browsers: Arc<dyn Browsers>,
    /// The browsers' logins that the user was last shown.
    pub(crate) shown: Mutex<HashMap<String, Shown>>,
    itself: Weak<Self>,
    pub(crate) registry: Mutex<Registry>,
    live: Mutex<HashMap<AccountId, Arc<Live>>>,
    sign_ins: Mutex<HashMap<String, Pending>>,
    /// Sign-ins have limits too, before there is an account to hold them.
    sign_in_keepers: Mutex<HashMap<Service, Arc<Keeper>>>,
    changed: watch::Sender<u64>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(crate) fn storage(error: impl std::fmt::Display) -> Failure {
    Failure::Storage(error.to_string())
}

pub(crate) fn from_api(error: ApiError) -> Failure {
    match error {
        ApiError::Stopped(refusal) => Failure::Stopped(refusal),
        ApiError::LoginRequired => Failure::Stopped(Refusal::SignIn),
        other => Failure::Service(other.to_string()),
    }
}

/// A random ID.
pub(crate) fn new_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

fn limits(service: Service) -> Limits {
    match service {
        // iCloud gets Proton's careful limits until its own are written.
        Service::Proton | Service::ICloud => Limits::PROTON,
    }
}

impl Hub {
    /// Opens the list of accounts.
    pub fn open(config: Config) -> Result<Arc<Self>, Failure> {
        Self::open_with(config, Arc::new(ThisComputer))
    }

    /// The same, with other browsers than this computer's.
    pub(crate) fn open_with(
        config: Config,
        browsers: Arc<dyn Browsers>,
    ) -> Result<Arc<Self>, Failure> {
        let registry = Registry::load(&config.folder).map_err(storage)?;
        let hub = Arc::new_cyclic(|itself| Self {
            config,
            itself: itself.clone(),
            browsers,
            shown: Mutex::default(),
            registry: Mutex::new(registry),
            live: Mutex::default(),
            sign_ins: Mutex::default(),
            sign_in_keepers: Mutex::default(),
            changed: watch::Sender::new(0),
        });
        let records = lock(&hub.registry).accounts.clone();
        for record in records {
            hub.bring_up(&record);
        }
        Ok(hub)
    }

    /// Changes whenever the accounts do.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Whether a sign-in is waiting for the user.
    #[must_use]
    pub fn is_signing_in(&self) -> bool {
        lock(&self.sign_ins)
            .values()
            .any(|pending| !pending.state.is_over())
    }

    pub(crate) fn bring_up(&self, record: &Record) -> Arc<Live> {
        let id = record.id.clone();
        let hub = self.itself.clone();
        let listener = Box::new(move |guard: &Guard, event: &Event| {
            if let Some(hub) = hub.upgrade() {
                hub.note(&id, guard.saved().clone(), event);
            }
        });
        let live = Arc::new(Live {
            keeper: Keeper::new(
                Guard::new(limits(record.service), record.guard.clone()),
                listener,
            ),
            ready: tokio::sync::Mutex::default(),
            smaller_asked: tokio::sync::Mutex::default(),
        });
        lock(&self.live).insert(record.id.clone(), Arc::clone(&live));
        live
    }

    /// Keeps a change of an account's protection, and tells the user.
    fn note(&self, id: &AccountId, saved: Saved, event: &Event) {
        tracing::info!(account = %id, kind = ?event.kind, reason = ?event.reason,
            status = ?event.status, code = ?event.code, "the account's state changed");
        let mut told = None;
        let changed = self.change(|registry| {
            let record = registry.get_mut(id).ok_or(Failure::Gone)?;
            record.guard = saved;
            if record.notify {
                told = notices::notice(&record.name, record.service.name(), event);
            }
            Ok(())
        });
        if let Err(error) = changed {
            tracing::error!(%error, "can't store that the account's state changed");
        }
        if self.config.notices
            && let Some((title, text)) = told
        {
            tokio::spawn(notices::show(title, text));
        }
    }

    /// Changes the list and stores it. If it can't be stored, nothing changes.
    pub(crate) fn change<T>(
        &self,
        change: impl FnOnce(&mut Registry) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let done = {
            let mut registry = lock(&self.registry);
            let mut new = registry.clone();
            let done = change(&mut new)?;
            new.save(&self.config.folder).map_err(storage)?;
            *registry = new;
            done
        };
        self.changed.send_modify(|count| *count += 1);
        Ok(done)
    }

    pub(crate) fn live(&self, id: &AccountId) -> Result<Arc<Live>, Failure> {
        lock(&self.live).get(id).cloned().ok_or(Failure::Gone)
    }

    /// Refuses an app that may not use the account.
    pub fn allow(&self, app: App, id: &AccountId) -> Result<(), Failure> {
        let registry = lock(&self.registry);
        let record = registry.get(id).ok_or(Failure::Gone)?;
        if app == App::Accounts || record.apps.contains(&app) {
            Ok(())
        } else {
            Err(Failure::NotAllowed)
        }
    }

    /// The accounts an app may use.
    #[must_use]
    pub fn list(&self, app: App) -> Vec<AccountInfo> {
        let registry = lock(&self.registry).clone();
        registry
            .accounts
            .iter()
            .filter(|record| app == App::Accounts || record.apps.contains(&app))
            .map(|record| AccountInfo {
                id: record.id.clone(),
                service: record.service,
                name: record.name.clone(),
                email: record.email.clone(),
                profile: record.profile.clone(),
                ways: record.ways.clone(),
                signed_in_at: record.signed_in_at,
                state: record.guard.state,
                waiting_until: Some(record.guard.wait_until / 1000).filter(|&until| until > now()),
                in_combined: record.in_combined,
                apps: record.apps.clone(),
                notify: record.notify,
                default_for: [],
            })
            .collect()
    }

    /// Waits for leave to send a call on an account.
    pub async fn admit(
        &self,
        id: &AccountId,
        kind: CallKind,
        call: &str,
    ) -> Result<Leave, Failure> {
        // The label comes from another process and is stored: cleaned again.
        let call = call_label(call);
        Ok(self.live(id)?.keeper.admit(kind, &call).await?)
    }

    /// Takes in how a call went. A sign that points to the network stops every
    /// account at the service.
    pub fn settle(&self, service: Service, leave: Leave, answer: &Answer) {
        leave.end(answer);
        if let Sign::StopService(reason) = answer.sign {
            self.pause_service(service, reason);
        }
    }

    fn pause_service(&self, service: Service, reason: Reason) {
        let ids: Vec<AccountId> = lock(&self.registry)
            .accounts
            .iter()
            .filter(|record| record.service == service)
            .map(|record| record.id.clone())
            .collect();
        for id in ids {
            if let Ok(live) = self.live(&id) {
                live.keeper.pause(reason);
            }
        }
    }

    /// The service of an account.
    pub fn service_of(&self, id: &AccountId) -> Result<Service, Failure> {
        lock(&self.registry)
            .get(id)
            .map(|record| record.service)
            .ok_or(Failure::Gone)
    }

    /// Uses the account's secret and clients. The first use reads the secret.
    async fn ready<T>(
        &self,
        id: &AccountId,
        read: impl FnOnce(&Ready) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let live = self.live(id)?;
        let mut held = live.ready.lock().await;
        if held.is_none() {
            let secret = self.config.secrets.load(id).await.map_err(storage)?;
            let secret = secret.ok_or(Failure::Stopped(Refusal::SignIn))?;
            let mut clients = BTreeMap::new();
            for &way in Way::ALL {
                if let Some(session) = secret.session(way) {
                    clients.insert(way, self.client(id, &live, way, session.clone())?);
                }
            }
            *held = Some(Ready { secret, clients });
        }
        held.as_ref().map_or(Err(Failure::Gone), read)
    }

    /// Where Proton is for sessions of a kind.
    fn proton(&self, way: Way) -> &str {
        match way {
            Way::ServicePage | Way::Browser => &self.config.proton,
            Way::Password => &self.config.proton_mail,
        }
    }

    /// The service's own client for one of an account's sessions.
    fn client(
        &self,
        id: &AccountId,
        live: &Live,
        way: Way,
        session: Session,
    ) -> Result<Arc<ApiClient>, Failure> {
        let gate = HubGate {
            hub: self.itself.clone(),
            service: Service::Proton,
            keeper: Arc::clone(&live.keeper),
            session: Some((id.clone(), way)),
        };
        let api = ApiClient::new(proton_client(way, self.proton(way)), Arc::new(gate))
            .map_err(from_api)?;
        api.set_session(Some(session));
        api.set_session_saver(Arc::new(Saver {
            hub: self.itself.clone(),
            account: id.clone(),
            way,
        }));
        Ok(Arc::new(api))
    }

    /// A client for an account, whichever session it has.
    async fn api(&self, id: &AccountId) -> Result<Arc<ApiClient>, Failure> {
        self.ready(id, |ready| {
            let api = ready.clients.values().next().cloned();
            api.ok_or(Failure::Stopped(Refusal::SignIn))
        })
        .await
    }

    /// The gate for a look before there is an account.
    pub(crate) fn sign_in_gate(&self, service: Service) -> Arc<dyn Gate> {
        Arc::new(HubGate {
            hub: self.itself.clone(),
            service,
            keeper: self.sign_in_keeper(service),
            session: None,
        })
    }

    /// The gate for the service's own calls on an account with a browser's
    /// login.
    pub(crate) fn account_gate(&self, id: &AccountId) -> Result<Arc<dyn Gate>, Failure> {
        Ok(Arc::new(HubGate {
            hub: self.itself.clone(),
            service: self.service_of(id)?,
            keeper: Arc::clone(&self.live(id)?.keeper),
            session: Some((id.clone(), Way::Browser)),
        }))
    }

    /// Keeps a renewed session.
    async fn keep(&self, id: &AccountId, way: Way, session: &Session) -> Result<(), Failure> {
        let live = self.live(id)?;
        let mut held = live.ready.lock().await;
        let ready = held.as_mut().ok_or(Failure::Gone)?;
        ready.secret.set_session(way, Some(session.clone()));
        let secret = &ready.secret;
        self.config.secrets.save(id, secret).await.map_err(storage)
    }

    /// One of an account's sessions ended. If it was the last, the account
    /// needs a new sign-in, and this returns false. Else only the apps that
    /// need it stop.
    fn lose(&self, id: &AccountId, lost: Way) -> bool {
        let mut told = None;
        let others = self.change(|registry| {
            let record = registry.get_mut(id).ok_or(Failure::Gone)?;
            if record.ways.iter().all(|&way| way == lost) {
                return Ok(false);
            }
            record.ways.retain(|&way| way != lost);
            // The smaller one is made again from the one with the password.
            if record.notify && lost == Way::Password {
                told = Some(notices::session_ended(record));
            }
            Ok(true)
        });
        if !matches!(others, Ok(true)) {
            return false;
        }
        tracing::info!(account = %id, way = ?lost, "one of the account's sessions ended");
        if self.config.notices
            && let Some((title, text)) = told
        {
            tokio::spawn(notices::show(title, text));
        }
        let (hub, id) = (self.itself.clone(), id.clone());
        // Later: the session's own client may hold the secret now.
        tokio::spawn(async move {
            if let Some(hub) = hub.upgrade()
                && let Err(error) = hub.forget_session(&id, lost).await
            {
                tracing::warn!(%error, "can't forget a session that ended");
            }
        });
        true
    }

    async fn forget_session(&self, id: &AccountId, way: Way) -> Result<(), Failure> {
        let live = self.live(id)?;
        let mut held = live.ready.lock().await;
        // Signed in anew meanwhile?
        let is_back = lock(&self.registry)
            .get(id)
            .is_none_or(|record| record.ways.contains(&way));
        let Some(ready) = held.as_mut().filter(|_| !is_back) else {
            return Ok(());
        };
        ready.clients.remove(&way);
        ready.secret.set_session(way, None);
        let secret = &ready.secret;
        self.config.secrets.save(id, secret).await.map_err(storage)
    }

    /// What an app needs to call the service itself.
    pub async fn credentials(
        &self,
        app: App,
        id: &AccountId,
    ) -> Result<ProtonCredentials, Failure> {
        // Refused while the account is stopped, so that nothing starts on it.
        match self.live(id)?.keeper.read(|guard, _| guard.state()) {
            State::Active => {}
            State::SignIn => return Err(Refusal::SignIn.into()),
            State::Paused { reason, .. } => return Err(Refusal::Paused(reason).into()),
        }
        let needed = self.service_of(id)?.way_for(app);
        if needed == Some(Way::ServicePage) {
            self.smaller_session(id, app).await?;
        }
        let (way, session, key_passphrases) = self
            .ready(id, |ready| {
                let (way, api) = match needed {
                    Some(way) => ready
                        .clients
                        .get_key_value(&way)
                        .ok_or(Failure::NeedsSignIn(app, way))?,
                    None => ready.clients.first_key_value().ok_or(Refusal::SignIn)?,
                };
                Ok((*way, api.session(), ready.secret.key_passphrases.clone()))
            })
            .await?;
        Ok(ProtonCredentials {
            way,
            base_url: self.proton(way).to_owned(),
            session: tokens(&session.ok_or(Refusal::SignIn)?),
            key_passphrases,
        })
    }

    /// Makes the session that an app needs which may do less, if the account has
    /// only the one that was made with the password. The app never gets that.
    async fn smaller_session(&self, id: &AccountId, app: App) -> Result<(), Failure> {
        let live = self.live(id)?;
        let mut asked = live.smaller_asked.lock().await;
        let with_password = self
            .ready(id, |ready| {
                if ready.clients.contains_key(&Way::ServicePage) {
                    return Ok(None);
                }
                Ok(ready.clients.get(&Way::Password).cloned())
            })
            .await?;
        let Some(with_password) = with_password else {
            return Ok(());
        };
        if asked.is_some_and(|at| at.elapsed() < SMALLER_PAUSE) {
            return Err(Failure::NeedsSignIn(app, Way::ServicePage));
        }
        let keeper = Arc::clone(&live.keeper);
        let service = self.service_of(id)?;
        let api = self.client_without_session(service, Way::ServicePage, keeper)?;
        match proton_auth::session_for_drive(&with_password, &api).await {
            Ok(()) => *asked = Some(tokio::time::Instant::now()),
            Err(proton_auth::AuthError::Api(error)) if error.is_offline() => {
                return Err(from_api(error));
            }
            Err(error) => {
                *asked = Some(tokio::time::Instant::now());
                tracing::warn!(account = %id, %error, "the service gave no smaller session");
                return Err(Failure::NeedsSignIn(app, Way::ServicePage));
            }
        }
        let session = api.session().ok_or(Refusal::SignIn)?;
        // Not before: a renewal of the other session needs this lock too.
        let mut held = live.ready.lock().await;
        let ready = held.as_mut().ok_or(Failure::Gone)?;
        let mut secret = ready.secret.clone();
        secret.set_session(Way::ServicePage, Some(session.clone()));
        let saved = self.config.secrets.save(id, &secret).await;
        saved.map_err(storage)?;
        ready.secret = secret;
        let client = self.client(id, &live, Way::ServicePage, session)?;
        ready.clients.insert(Way::ServicePage, client);
        self.edit(id, |record| add_way(record, Way::ServicePage))
    }

    /// Newer tokens than `failed`. Several apps asking at once cost one call.
    pub async fn renew(&self, id: &AccountId, failed: &Tokens) -> Result<Tokens, Failure> {
        // The app's session, by its ID: an account can have two.
        let api = self
            .ready(id, |ready| {
                let mut apis = ready.clients.values();
                apis.find(|api| api.session().is_some_and(|s| s.uid == failed.uid))
                    .cloned()
                    .ok_or(Failure::Stopped(Refusal::SignIn))
            })
            .await?;
        let session = api
            .renewed_session(&failed.access_token)
            .await
            .map_err(from_api)?;
        Ok(tokens(&session))
    }

    /// Begins a sign-in on the service's page and watches it in the background.
    pub async fn begin_sign_in(&self, service: Service) -> Result<SignIn, Failure> {
        let api = self.sign_in_client(service, Way::ServicePage)?;
        let login = BrowserLogin::start(&api).await.map_err(sign_in_failed)?;
        let sign_in = SignIn {
            id: new_id(),
            url: login.url().to_owned(),
            code: login.user_code().to_owned(),
        };
        let poll = self.config.sign_in_poll;
        // Listed before the task runs, so the task always finds it.
        let mut sign_ins = self.only_sign_in();
        let task = tokio::spawn(end_sign_in(
            self.itself.clone(),
            sign_in.id.clone(),
            async move |hub: Weak<Self>| {
                let passphrases = wait_for_approval(&login, &api, poll).await?;
                let hub = hub.upgrade().ok_or(Failure::Gone)?;
                let user = api.user().await.map_err(from_api)?;
                let addresses = api.addresses().await.map_err(from_api)?;
                // An account whose keys stay closed is no use to any app.
                let _keys =
                    proton_auth::unlock(&user, &addresses, &passphrases).map_err(sign_in_failed)?;
                let session = api.session().ok_or(Refusal::SignIn)?;
                hub.add(Way::ServicePage, session, &user, &addresses, passphrases)
                    .await
            },
        ));
        let pending = Pending {
            state: SignInState::Waiting,
            end: End::Stop(task.abort_handle()),
        };
        sign_ins.insert(sign_in.id.clone(), pending);
        Ok(sign_in)
    }

    /// Signs in with the password, in the background. Returns the sign-in's ID.
    pub fn sign_in_with_password(
        &self,
        service: Service,
        address: &str,
        password: Typed,
    ) -> Result<String, Failure> {
        let address = address.trim().to_owned();
        if address.is_empty() || password.0.is_empty() {
            return Err(Failure::Invalid(
                "Type the address and the password.".to_owned(),
            ));
        }
        let id = new_id();
        let (sender, answers) = mpsc::channel(1);
        let mut sign_ins = self.only_sign_in();
        let user = PasswordUser {
            id: id.clone(),
            answers,
        };
        tokio::spawn(end_sign_in(
            self.itself.clone(),
            id.clone(),
            async move |hub: Weak<Self>| {
                let hub = hub.upgrade().ok_or(Failure::Gone)?;
                match service {
                    Service::Proton => proton::sign_in(&hub, user, &address, password).await,
                    Service::ICloud => {
                        drop((user, address, password));
                        Err(Failure::Invalid(
                            "iCloud takes no password here.".to_owned(),
                        ))
                    }
                }
            },
        ));
        let pending = Pending {
            state: SignInState::Waiting,
            end: End::Hang(sender),
        };
        sign_ins.insert(id.clone(), pending);
        Ok(id)
    }

    /// Passes on what the user typed for a sign-in that waits for it.
    pub fn answer_sign_in(&self, id: &str, answer: Typed) -> Result<(), Failure> {
        let mut sign_ins = lock(&self.sign_ins);
        let pending = sign_ins.get_mut(id).ok_or(Failure::Gone)?;
        match (&pending.state, &pending.end) {
            (
                SignInState::HumanCheck { .. }
                | SignInState::Code { .. }
                | SignInState::SecondPassword { .. },
                End::Hang(sender),
            ) => {
                sender.try_send(answer).map_err(|_| Failure::Gone)?;
                pending.state = SignInState::Waiting;
                Ok(())
            }
            _ => Err(Failure::Invalid(
                "The sign-in does not wait for an answer.".to_owned(),
            )),
        }
    }

    /// Gives up any older sign-in: there is one at a time.
    fn only_sign_in(&self) -> MutexGuard<'_, HashMap<String, Pending>> {
        let mut sign_ins = lock(&self.sign_ins);
        sign_ins.clear();
        sign_ins
    }

    /// Says how a sign-in goes. False if it was given up.
    pub(crate) fn show_sign_in(&self, id: &str, state: SignInState) -> bool {
        let mut sign_ins = lock(&self.sign_ins);
        let Some(pending) = sign_ins.get_mut(id) else {
            return false;
        };
        pending.state = state;
        true
    }

    /// A client without a session, for signing in.
    pub(crate) fn sign_in_client(&self, service: Service, way: Way) -> Result<ApiClient, Failure> {
        self.client_without_session(service, way, self.sign_in_keeper(service))
    }

    fn client_without_session(
        &self,
        service: Service,
        way: Way,
        keeper: Arc<Keeper>,
    ) -> Result<ApiClient, Failure> {
        let gate = HubGate {
            hub: self.itself.clone(),
            service,
            keeper,
            session: None,
        };
        ApiClient::new(proton_client(way, self.proton(way)), Arc::new(gate)).map_err(from_api)
    }

    /// The keeper for sign-ins. A paused one is replaced: the user trying again
    /// is what resumes it.
    fn sign_in_keeper(&self, service: Service) -> Arc<Keeper> {
        let mut keepers = lock(&self.sign_in_keepers);
        let paused = keepers
            .get(&service)
            .is_none_or(|keeper| keeper.read(|guard, _| guard.state() != State::Active));
        if paused {
            let guard = Guard::new(limits(service), Saved::default());
            keepers.insert(service, Keeper::new(guard, Box::new(|_, _| {})));
        }
        Arc::clone(&keepers[&service])
    }

    /// How a sign-in goes.
    pub fn sign_in_state(&self, id: &str) -> Result<SignInState, Failure> {
        lock(&self.sign_ins)
            .get(id)
            .map(|pending| pending.state.clone())
            .ok_or(Failure::Gone)
    }

    /// Gives a sign-in up.
    pub fn cancel_sign_in(&self, id: &str) {
        lock(&self.sign_ins).remove(id);
    }

    /// Adds the account that was signed in to, or renews its sign-in. Its keys
    /// are known to open.
    pub(crate) async fn add(
        &self,
        way: Way,
        session: Session,
        user: &User,
        addresses: &[Address],
        key_passphrases: KeyPassphrases,
    ) -> Result<AccountId, Failure> {
        let service = Service::Proton;
        let first = addresses.first();
        let email = first.map_or_else(|| user.name.clone(), |address| address.email.clone());
        let display_name = first
            .and_then(|address| address.display_name.clone())
            .unwrap_or_default();
        let profile = profile(user, display_name);

        let known = lock(&self.registry)
            .accounts
            .iter()
            .find(|record| record.service == service && record.user == user.id)
            .cloned();
        let Some(known) = known else {
            let id = AccountId(new_id());
            let secret = Secret::new(way, session, key_passphrases);
            let saved = self.config.secrets.save(&id, &secret).await;
            saved.map_err(storage)?;
            // One choice for all of them in the window.
            let notify = lock(&self.registry).accounts.iter().all(|one| one.notify);
            let record = Record {
                id: id.clone(),
                service,
                user: user.id.clone(),
                name: email.clone(),
                email,
                profile,
                ways: vec![way],
                signed_in_at: now(),
                in_combined: true,
                apps: service.apps(way).collect(),
                notify,
                guard: Saved::default(),
            };
            self.bring_up(&record);
            self.change(|registry| {
                registry.accounts.push(record);
                Ok(())
            })?;
            return Ok(id);
        };

        let id = known.id;
        let live = self.live(&id)?;
        {
            let mut held = live.ready.lock().await;
            let before = match held.as_ref() {
                Some(ready) => Some(ready.secret.clone()),
                None => self.config.secrets.load(&id).await.map_err(storage)?,
            };
            let mut secret = Secret::new(way, session.clone(), key_passphrases);
            // Its other session goes on, if it still has one.
            for other in known.ways.into_iter().filter(|&other| other != way) {
                let session = before.as_ref().and_then(|before| before.session(other));
                secret.set_session(other, session.cloned());
            }
            let saved = self.config.secrets.save(&id, &secret).await;
            saved.map_err(storage)?;
            if let Some(ready) = held.as_mut() {
                // The other session's client stays: it may be renewing it now.
                ready.secret = secret;
                let client = self.client(&id, &live, way, session)?;
                ready.clients.insert(way, client);
            }
        }
        self.change(|registry| {
            let record = registry.get_mut(&id).ok_or(Failure::Gone)?;
            record.email = email;
            record.profile = profile;
            record.signed_in_at = now();
            // The user signed in for the apps that it wasn't signed in for.
            let covered: Vec<App> = record
                .ways
                .iter()
                .flat_map(|&way| service.apps(way))
                .collect();
            let new = service.apps(way).filter(|app| !covered.contains(app));
            record.apps.extend(new);
            record.apps.sort_unstable();
            record.apps.dedup();
            add_way(record, way);
            Ok(())
        })?;
        live.keeper.signed_in();
        Ok(id)
    }

    /// Changes one account.
    pub fn edit(&self, id: &AccountId, edit: impl FnOnce(&mut Record)) -> Result<(), Failure> {
        self.change(|registry| {
            edit(registry.get_mut(id).ok_or(Failure::Gone)?);
            Ok(())
        })
    }

    /// Names an account.
    pub fn set_name(&self, id: &AccountId, name: &str) -> Result<(), Failure> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > LONGEST_NAME {
            return Err(Failure::Invalid(format!(
                "A name has 1 to {LONGEST_NAME} characters."
            )));
        }
        self.edit(id, |record| name.clone_into(&mut record.name))
    }

    /// Lets an app use an account, or not.
    pub fn set_access(&self, id: &AccountId, app: App, allowed: bool) -> Result<(), Failure> {
        if !App::USERS.contains(&app) {
            return Err(Failure::Invalid(
                "Connectivity always sees every account.".to_owned(),
            ));
        }
        self.edit(id, |record| {
            record.apps.retain(|&other| other != app);
            if allowed {
                record.apps.push(app);
                record.apps.sort_unstable();
            }
        })
    }

    /// Orders the accounts. Every account must be named once.
    pub fn set_order(&self, order: &[AccountId]) -> Result<(), Failure> {
        self.change(|registry| {
            let mut left = std::mem::take(&mut registry.accounts);
            for id in order {
                let at = left
                    .iter()
                    .position(|record| &record.id == id)
                    .ok_or(Failure::Gone)?;
                registry.accounts.push(left.remove(at));
            }
            if left.is_empty() {
                Ok(())
            } else {
                Err(Failure::Invalid(
                    "The order leaves accounts out.".to_owned(),
                ))
            }
        })
    }

    /// Stops an account, because the user wants to.
    pub fn pause(&self, id: &AccountId) -> Result<(), Failure> {
        self.live(id)?.keeper.pause(Reason::ByUser);
        Ok(())
    }

    /// Checks with one call whether a paused account works again.
    pub async fn resume(&self, id: &AccountId) -> Result<(), Failure> {
        if self.service_of(id)? == Service::ICloud {
            return self.resume_login(id).await;
        }
        let live = self.live(id)?;
        let api = self.api(id).await?;
        if live.keeper.begin_resume() {
            let user = api.check().await.map_err(from_api)?;
            self.edit(id, |record| {
                record.profile = profile(&user, record.profile.display_name.clone());
            })?;
        }
        Ok(())
    }

    /// Reads an account's profile again.
    pub async fn refresh(&self, id: &AccountId) -> Result<(), Failure> {
        if self.service_of(id)? == Service::ICloud {
            return self.look_again(id).await;
        }
        let user = self.api(id).await?.user().await.map_err(from_api)?;
        self.edit(id, |record| {
            record.profile = profile(&user, record.profile.display_name.clone());
        })
    }

    /// What happened to an account.
    pub fn history(&self, id: &AccountId) -> Result<Vec<Event>, Failure> {
        let registry = lock(&self.registry);
        let record = registry.get(id).ok_or(Failure::Gone)?;
        Ok(record.guard.history.iter().cloned().collect())
    }

    /// Ends the session at the service and forgets the account. Returns whether
    /// the service confirmed it: a paused or offline account is forgotten here,
    /// but its session stays open there until the user ends it.
    pub async fn sign_out(&self, id: &AccountId) -> Result<bool, Failure> {
        if self.service_of(id)? == Service::ICloud {
            return self.forget_login(id).await;
        }
        let apis = self
            .ready(id, |ready| {
                Ok(ready.clients.values().cloned().collect::<Vec<_>>())
            })
            .await
            .unwrap_or_default();
        let mut ended = !apis.is_empty();
        for api in apis {
            ended &= api.logout().await.is_ok();
        }
        self.forget(id).await?;
        Ok(ended)
    }

    /// Removes an account and its secret from this computer.
    pub(crate) async fn forget(&self, id: &AccountId) -> Result<(), Failure> {
        self.config.secrets.remove(id).await.map_err(storage)?;
        self.change(|registry| {
            registry.accounts.retain(|record| &record.id != id);
            Ok(())
        })?;
        lock(&self.live).remove(id);
        Ok(())
    }
}

fn add_way(record: &mut Record, way: Way) {
    if !record.ways.contains(&way) {
        record.ways.push(way);
        record.ways.sort_unstable();
    }
}

/// Runs a sign-in to its end, and says how it went.
async fn end_sign_in(
    hub: Weak<Hub>,
    id: String,
    sign_in: impl AsyncFnOnce(Weak<Hub>) -> Result<AccountId, Failure>,
) {
    let state = match sign_in(hub.clone()).await {
        Ok(account) => SignInState::Done(account),
        Err(failure) => SignInState::Failed(failure.to_string()),
    };
    if let Some(hub) = hub.upgrade() {
        hub.show_sign_in(&id, state);
        hub.changed.send_modify(|count| *count += 1);
    }
}

/// Asks until the user approved, the link expired or the service said stop.
/// Being offline for a moment doesn't end the sign-in.
async fn wait_for_approval(
    login: &BrowserLogin,
    api: &ApiClient,
    poll: Duration,
) -> Result<KeyPassphrases, Failure> {
    let started = tokio::time::Instant::now();
    loop {
        tokio::time::sleep(poll).await;
        match login.poll(api).await {
            Ok(Some(passphrases)) => return Ok(passphrases),
            Ok(None) => {}
            Err(proton_auth::AuthError::Api(error))
                if error.is_offline() && started.elapsed() < SIGN_IN_TIMEOUT => {}
            Err(error) => return Err(sign_in_failed(error)),
        }
    }
}

pub(crate) fn sign_in_failed(error: proton_auth::AuthError) -> Failure {
    match error {
        proton_auth::AuthError::Api(error) if error.is_wrong_password() => {
            Failure::Service("Proton did not accept the address and password.".to_owned())
        }
        proton_auth::AuthError::Api(error) => from_api(error),
        other => Failure::Service(other.to_string()),
    }
}

fn tokens(session: &Session) -> Tokens {
    Tokens {
        uid: session.uid.clone(),
        access_token: session.access_token.clone(),
    }
}

fn profile(user: &User, display_name: String) -> Profile {
    Profile {
        display_name,
        used_space: user.used_space,
        max_space: user.max_space,
    }
}

/// The gate for the service's own calls: like an app's, without the socket.
struct HubGate {
    hub: Weak<Hub>,
    service: Service,
    keeper: Arc<Keeper>,
    /// Whose calls they are; a sign-in has no account yet.
    session: Option<(AccountId, Way)>,
}

struct HubPass {
    hub: Weak<Hub>,
    service: Service,
    session: Option<(AccountId, Way)>,
    leave: Leave,
}

#[async_trait]
impl Gate for HubGate {
    async fn enter(&self, kind: CallKind, call: &str) -> Result<Box<dyn Pass>, Refusal> {
        Ok(Box::new(HubPass {
            leave: self.keeper.admit(kind, call).await?,
            hub: self.hub.clone(),
            service: self.service,
            session: self.session.clone(),
        }))
    }
}

#[async_trait]
impl Pass for HubPass {
    async fn finish(self: Box<Self>, mut answer: Answer) {
        match self.hub.upgrade() {
            Some(hub) => {
                if answer.sign == Sign::SignInAgain
                    && let Some((id, way)) = &self.session
                    && hub.lose(id, *way)
                {
                    // The account's other session goes on.
                    answer.sign = Sign::Ordinary;
                }
                hub.settle(self.service, self.leave, &answer);
            }
            None => self.leave.end(&answer),
        }
    }
}

/// Stores every renewed session before it's used: the old refresh token is
/// dead by then.
struct Saver {
    hub: Weak<Hub>,
    account: AccountId,
    way: Way,
}

impl SessionSaver for Saver {
    fn save<'a>(
        &'a self,
        session: &'a Session,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let hub = self.hub.upgrade().ok_or("the service ends")?;
            hub.keep(&self.account, self.way, session)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestService;

    fn open(folder: &std::path::Path) -> Arc<Hub> {
        Hub::open(TestService::config(folder)).expect("opens")
    }

    fn session(uid: &str) -> Session {
        Session {
            uid: uid.to_owned(),
            access_token: format!("access of {uid}"),
            refresh_token: "refresh".to_owned(),
        }
    }

    fn user() -> User {
        let user = serde_json::json!({ "ID": "someone", "Name": "someone@example.org" });
        serde_json::from_value(user).expect("a user")
    }

    async fn sign_in(hub: &Hub, way: Way, uid: &str) -> AccountId {
        hub.add(way, session(uid), &user(), &[], KeyPassphrases::default())
            .await
            .expect("is added")
    }

    async fn uid(hub: &Hub, app: App, id: &AccountId) -> Result<String, Failure> {
        let credentials = hub.credentials(app, id).await?;
        Ok(credentials.session.uid.clone())
    }

    #[tokio::test]
    async fn an_account_holds_a_session_for_each_way() {
        let folder = tempfile::tempdir().expect("a folder");
        let hub = open(folder.path());
        let id = sign_in(&hub, Way::Password, "one").await;
        assert_eq!(hub.list(App::Accounts)[0].apps, App::USERS);
        assert_eq!(uid(&hub, App::Mail, &id).await, Ok("one".to_owned()));
        // Drive never gets the session that may do everything: Proton is asked
        // for a smaller one, and doesn't answer here.
        let refused = uid(&hub, App::Drive, &id).await;
        assert!(matches!(refused, Err(Failure::Service(_))), "{refused:?}");

        // The other way: the same account, for more apps.
        hub.set_access(&id, App::Mail, false).expect("sets");
        assert_eq!(sign_in(&hub, Way::ServicePage, "two").await, id);
        let listed = &hub.list(App::Accounts)[0];
        assert_eq!(listed.ways, Way::ALL);
        assert_eq!(listed.apps, [App::Drive, App::Calendar], "Mail stays off");
        assert_eq!(uid(&hub, App::Drive, &id).await, Ok("two".to_owned()));
        assert_eq!(uid(&hub, App::Calendar, &id).await, Ok("one".to_owned()));

        // Signing in again replaces only that session, also after a restart.
        sign_in(&hub, Way::Password, "three").await;
        drop(hub);
        let hub = open(folder.path());
        assert_eq!(uid(&hub, App::Drive, &id).await, Ok("two".to_owned()));
        assert_eq!(uid(&hub, App::Calendar, &id).await, Ok("three".to_owned()));
        let credentials = hub.credentials(App::Calendar, &id).await;
        assert_eq!(credentials.expect("may").way, Way::Password);
    }

    #[tokio::test]
    async fn a_smaller_session_is_not_asked_for_again_and_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let hub = open(folder.path());
        let id = sign_in(&hub, Way::Password, "one").await;
        // As after a refusal.
        let live = hub.live(&id).expect("is there");
        *live.smaller_asked.lock().await = Some(tokio::time::Instant::now());
        let refused = uid(&hub, App::Drive, &id).await;
        assert_eq!(
            refused,
            Err(Failure::NeedsSignIn(App::Drive, Way::ServicePage))
        );
        uid(&hub, App::Mail, &id).await.expect("goes on");
    }

    #[tokio::test]
    async fn signing_in_with_the_password_turns_on_only_the_new_apps() {
        let folder = tempfile::tempdir().expect("a folder");
        let hub = open(folder.path());
        let id = sign_in(&hub, Way::ServicePage, "one").await;
        assert_eq!(hub.list(App::Accounts)[0].apps, [App::Drive]);
        hub.set_access(&id, App::Drive, false).expect("sets");
        sign_in(&hub, Way::Password, "two").await;
        let listed = &hub.list(App::Accounts)[0];
        assert_eq!(listed.apps, [App::Mail, App::Calendar], "Drive stays off");
    }

    #[tokio::test]
    async fn a_session_that_ends_stops_only_its_own_apps() {
        let folder = tempfile::tempdir().expect("a folder");
        let hub = open(folder.path());
        let id = sign_in(&hub, Way::ServicePage, "one").await;
        sign_in(&hub, Way::Password, "two").await;
        uid(&hub, App::Mail, &id).await.expect("may");

        assert!(hub.lose(&id, Way::Password), "the other goes on");
        hub.forget_session(&id, Way::Password)
            .await
            .expect("forgets");
        assert_eq!(
            uid(&hub, App::Mail, &id).await,
            Err(Failure::NeedsSignIn(App::Mail, Way::Password))
        );
        uid(&hub, App::Drive, &id).await.expect("goes on");
        let stored = hub.config.secrets.load(&id).await.expect("reads");
        assert!(stored.is_some_and(|secret| secret.session(Way::Password).is_none()));
        assert!(!hub.lose(&id, Way::ServicePage), "it was the last");
    }

    #[tokio::test]
    async fn a_renewed_session_is_stored_beside_the_other() {
        let folder = tempfile::tempdir().expect("a folder");
        let hub = open(folder.path());
        let id = sign_in(&hub, Way::ServicePage, "one").await;
        sign_in(&hub, Way::Password, "two").await;
        uid(&hub, App::Mail, &id).await.expect("may");
        let mut renewed = session("two");
        renewed.refresh_token = "newer".to_owned();
        hub.keep(&id, Way::Password, &renewed).await.expect("keeps");
        let stored = hub.config.secrets.load(&id).await.expect("reads");
        let stored = stored.expect("is there");
        let kept = |way| {
            let session = stored.session(way).expect("a session");
            (session.uid.as_str(), session.refresh_token.as_str())
        };
        assert_eq!(kept(Way::Password), ("two", "newer"));
        assert_eq!(kept(Way::ServicePage), ("one", "refresh"));
    }
}
