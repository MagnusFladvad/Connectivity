//! The service's state: the accounts, their guards and their sign-ins.

use std::collections::HashMap;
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
    Tokens,
};
use async_trait::async_trait;
use proton_api::{ApiClient, ApiClientConfig, ApiError, Session, SessionSaver, User};
use proton_auth::{BrowserLogin, KeyPassphrases, SIGN_IN_TIMEOUT};
use tokio::sync::{OnceCell, watch};

use crate::notices;
use crate::registry::{Record, Registry};
use crate::secrets::{Secret, Secrets};

/// The longest name the user may give an account.
const LONGEST_NAME: usize = 80;

/// How the service is set up.
#[derive(Clone, Debug)]
pub struct Config {
    /// Its folder for the list of accounts.
    pub folder: PathBuf,
    /// Where the secrets are.
    pub secrets: Secrets,
    /// Where Proton is.
    pub proton: String,
    /// How often to ask whether a sign-in was approved.
    pub sign_in_poll: Duration,
    /// Whether to show notices on the desktop.
    pub notices: bool,
}

/// What an account needs to run, made when it's first used.
struct Ready {
    api: Arc<ApiClient>,
    key_passphrases: KeyPassphrases,
}

/// An account while the service runs.
struct Live {
    keeper: Arc<Keeper>,
    ready: Mutex<Arc<OnceCell<Ready>>>,
}

struct Pending {
    state: SignInState,
    task: Option<tokio::task::AbortHandle>,
}

/// The service's state.
pub struct Hub {
    config: Config,
    itself: Weak<Self>,
    registry: Mutex<Registry>,
    live: Mutex<HashMap<AccountId, Arc<Live>>>,
    sign_ins: Mutex<HashMap<String, Pending>>,
    /// Sign-ins have limits too, before there is an account to hold them.
    sign_in_keepers: Mutex<HashMap<Service, Arc<Keeper>>>,
    changed: watch::Sender<u64>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn storage(error: impl std::fmt::Display) -> Failure {
    Failure::Storage(error.to_string())
}

fn from_api(error: ApiError) -> Failure {
    match error {
        ApiError::Stopped(refusal) => Failure::Stopped(refusal),
        ApiError::LoginRequired => Failure::Stopped(Refusal::SignIn),
        other => Failure::Service(other.to_string()),
    }
}

/// A random ID.
fn new_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

fn limits(service: Service) -> Limits {
    match service {
        Service::Proton => Limits::PROTON,
    }
}

impl Hub {
    /// Opens the list of accounts.
    pub fn open(config: Config) -> Result<Arc<Self>, Failure> {
        let registry = Registry::load(&config.folder).map_err(storage)?;
        let hub = Arc::new_cyclic(|itself| Self {
            config,
            itself: itself.clone(),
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
            .any(|pending| pending.state == SignInState::Waiting)
    }

    fn bring_up(&self, record: &Record) -> Arc<Live> {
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
            ready: Mutex::default(),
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
    fn change<T>(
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

    fn live(&self, id: &AccountId) -> Result<Arc<Live>, Failure> {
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
                signed_in_at: record.signed_in_at,
                state: record.guard.state,
                waiting_until: Some(record.guard.wait_until / 1000).filter(|&until| until > now()),
                in_combined: record.in_combined,
                apps: record.apps.clone(),
                default_for: App::USERS
                    .iter()
                    .copied()
                    .filter(|&app| registry.default_for(app) == Some(&record.id))
                    .collect(),
                notify: record.notify,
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

    /// The service's own client for an account. The first use reads the secret.
    async fn ready<T>(&self, id: &AccountId, read: impl FnOnce(&Ready) -> T) -> Result<T, Failure> {
        let live = self.live(id)?;
        let cell = Arc::clone(&*lock(&live.ready));
        let ready = cell
            .get_or_try_init(|| async {
                let secret = self
                    .config
                    .secrets
                    .load(id)
                    .await
                    .map_err(storage)?
                    .ok_or(Failure::Stopped(Refusal::SignIn))?;
                self.make_ready(id, &live, secret)
            })
            .await?;
        Ok(read(ready))
    }

    fn make_ready(&self, id: &AccountId, live: &Live, secret: Secret) -> Result<Ready, Failure> {
        let gate = HubGate {
            hub: self.itself.clone(),
            service: Service::Proton,
            keeper: Arc::clone(&live.keeper),
        };
        let api = ApiClient::new(
            ApiClientConfig::new(self.config.proton.clone()),
            Arc::new(gate),
        )
        .map_err(from_api)?;
        api.set_session(Some(secret.session));
        api.set_session_saver(Arc::new(Saver {
            secrets: self.config.secrets.clone(),
            account: id.clone(),
            key_passphrases: secret.key_passphrases.clone(),
        }));
        Ok(Ready {
            api: Arc::new(api),
            key_passphrases: secret.key_passphrases,
        })
    }

    async fn api(&self, id: &AccountId) -> Result<Arc<ApiClient>, Failure> {
        self.ready(id, |ready| Arc::clone(&ready.api)).await
    }

    /// What an app needs to call the service itself.
    pub async fn credentials(&self, id: &AccountId) -> Result<ProtonCredentials, Failure> {
        // Refused while the account is stopped, so that nothing starts on it.
        match self.live(id)?.keeper.read(|guard, _| guard.state()) {
            State::Active => {}
            State::SignIn => return Err(Refusal::SignIn.into()),
            State::Paused { reason, .. } => return Err(Refusal::Paused(reason).into()),
        }
        let (session, key_passphrases) = self
            .ready(id, |ready| {
                (ready.api.session(), ready.key_passphrases.clone())
            })
            .await?;
        Ok(ProtonCredentials {
            base_url: self.config.proton.clone(),
            session: tokens(&session.ok_or(Refusal::SignIn)?),
            key_passphrases,
        })
    }

    /// Newer tokens than `failed`. Several apps asking at once cost one call.
    pub async fn renew(&self, id: &AccountId, failed: &Tokens) -> Result<Tokens, Failure> {
        let api = self.api(id).await?;
        let session = api
            .renewed_session(&failed.access_token)
            .await
            .map_err(from_api)?;
        Ok(tokens(&session))
    }

    /// Begins a sign-in and watches it in the background.
    pub async fn begin_sign_in(&self, service: Service) -> Result<SignIn, Failure> {
        // One at a time: an older one was given up.
        for pending in lock(&self.sign_ins).values_mut() {
            if let Some(task) = pending.task.take() {
                task.abort();
            }
        }
        lock(&self.sign_ins).clear();
        let gate = HubGate {
            hub: self.itself.clone(),
            service,
            keeper: self.sign_in_keeper(service),
        };
        let api = ApiClient::new(
            ApiClientConfig::new(self.config.proton.clone()),
            Arc::new(gate),
        )
        .map_err(from_api)?;
        let login = BrowserLogin::start(&api).await.map_err(sign_in_failed)?;
        let sign_in = SignIn {
            id: new_id(),
            url: login.url().to_owned(),
            code: login.user_code().to_owned(),
        };
        let hub = self.itself.clone();
        let id = sign_in.id.clone();
        let poll = self.config.sign_in_poll;
        // Listed before the task runs, so the task always finds it.
        let mut sign_ins = lock(&self.sign_ins);
        let task = tokio::spawn(async move {
            let approved = wait_for_approval(&login, &api, poll).await;
            let Some(hub) = hub.upgrade() else { return };
            let state = match approved {
                Ok(passphrases) => match hub.add(service, &api, passphrases).await {
                    Ok(account) => SignInState::Done(account),
                    Err(failure) => SignInState::Failed(failure.to_string()),
                },
                Err(failure) => SignInState::Failed(failure.to_string()),
            };
            if let Some(pending) = lock(&hub.sign_ins).get_mut(&id) {
                pending.state = state;
            }
            hub.changed.send_modify(|count| *count += 1);
        });
        sign_ins.insert(
            sign_in.id.clone(),
            Pending {
                state: SignInState::Waiting,
                task: Some(task.abort_handle()),
            },
        );
        Ok(sign_in)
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
        if let Some(Pending {
            task: Some(task), ..
        }) = lock(&self.sign_ins).remove(id)
        {
            task.abort();
        }
    }

    /// Adds the account that was signed in to, or renews its sign-in.
    async fn add(
        &self,
        service: Service,
        api: &ApiClient,
        key_passphrases: KeyPassphrases,
    ) -> Result<AccountId, Failure> {
        let user = api.user().await.map_err(from_api)?;
        let addresses = api.addresses().await.map_err(from_api)?;
        // An account whose keys stay closed is no use to any app.
        let _keys = proton_auth::unlock(&user, &addresses, &key_passphrases)
            .map_err(|error| Failure::Service(error.to_string()))?;
        let first = addresses.first();
        let email = first.map_or_else(|| user.name.clone(), |address| address.email.clone());
        let display_name = first
            .and_then(|address| address.display_name.clone())
            .unwrap_or_default();
        let session = api.session().ok_or(Refusal::SignIn)?;
        let secret = Secret {
            session,
            key_passphrases,
        };

        let known = lock(&self.registry)
            .accounts
            .iter()
            .find(|record| record.service == service && record.user == user.id)
            .map(|record| record.id.clone());
        let id = known.clone().unwrap_or_else(|| AccountId(new_id()));
        self.config
            .secrets
            .save(&id, &secret)
            .await
            .map_err(storage)?;
        let profile = profile(&user, display_name);
        if known.is_some() {
            self.change(|registry| {
                let record = registry.get_mut(&id).ok_or(Failure::Gone)?;
                record.email = email;
                record.profile = profile;
                record.signed_in_at = now();
                Ok(())
            })?;
            let live = self.live(&id)?;
            // The next use reads the new sign-in.
            *lock(&live.ready) = Arc::default();
            live.keeper.signed_in();
        } else {
            let record = Record {
                id: id.clone(),
                service,
                user: user.id.clone(),
                name: email.clone(),
                email,
                profile,
                signed_in_at: now(),
                in_combined: true,
                apps: App::USERS.to_vec(),
                notify: true,
                guard: Saved::default(),
            };
            self.bring_up(&record);
            self.change(|registry| {
                registry.accounts.push(record);
                Ok(())
            })?;
        }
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
                "Accounts always sees every account.".to_owned(),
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

    /// Makes an account the one an app uses for new things.
    pub fn set_default(&self, app: App, id: &AccountId) -> Result<(), Failure> {
        self.allow(app, id)?;
        self.change(|registry| {
            registry.defaults.insert(app, id.clone());
            Ok(())
        })
    }

    /// Stops an account, because the user wants to.
    pub fn pause(&self, id: &AccountId) -> Result<(), Failure> {
        self.live(id)?.keeper.pause(Reason::ByUser);
        Ok(())
    }

    /// Checks with one call whether a paused account works again.
    pub async fn resume(&self, id: &AccountId) -> Result<(), Failure> {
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
        self.live(id)?;
        let ended = match self.api(id).await {
            Ok(api) => api.logout().await.is_ok(),
            Err(_) => false,
        };
        self.config.secrets.remove(id).await.map_err(storage)?;
        self.change(|registry| {
            registry.accounts.retain(|record| &record.id != id);
            registry.defaults.retain(|_, account| account != id);
            Ok(())
        })?;
        lock(&self.live).remove(id);
        Ok(ended)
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

fn sign_in_failed(error: proton_auth::AuthError) -> Failure {
    match error {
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
}

struct HubPass {
    hub: Weak<Hub>,
    service: Service,
    leave: Leave,
}

#[async_trait]
impl Gate for HubGate {
    async fn enter(&self, kind: CallKind, call: &str) -> Result<Box<dyn Pass>, Refusal> {
        Ok(Box::new(HubPass {
            leave: self.keeper.admit(kind, call).await?,
            hub: self.hub.clone(),
            service: self.service,
        }))
    }
}

#[async_trait]
impl Pass for HubPass {
    async fn finish(self: Box<Self>, answer: Answer) {
        match self.hub.upgrade() {
            Some(hub) => hub.settle(self.service, self.leave, &answer),
            None => self.leave.end(&answer),
        }
    }
}

/// Stores every renewed session before it's used: the old refresh token is
/// dead by then.
struct Saver {
    secrets: Secrets,
    account: AccountId,
    key_passphrases: KeyPassphrases,
}

impl SessionSaver for Saver {
    fn save<'a>(
        &'a self,
        session: &'a Session,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let secret = Secret {
                session: session.clone(),
                key_passphrases: self.key_passphrases.clone(),
            };
            self.secrets
                .save(&self.account, &secret)
                .await
                .map_err(|error| error.to_string())
        })
    }
}
