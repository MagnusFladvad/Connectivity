//! What goes over the socket: one JSON object per line. A connection carries
//! one request and its answer, except for [`Request::Watch`] (an answer per
//! change) and [`Request::Enter`] (the call's outcome follows).

use std::fmt;

use account_guard::{CallKind, Event, Refusal, State};
use proton_auth::KeyPassphrases;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

/// An account's ID in Connectivity. It says nothing about the account.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub String);

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A service an account is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    /// Proton.
    Proton,
    /// Apple's iCloud.
    ICloud,
}

impl Service {
    /// Every service there is a sign-in for.
    pub const ALL: &'static [Self] = &[Self::Proton, Self::ICloud];

    /// Its name, for the user.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Proton => "Proton",
            Self::ICloud => "iCloud",
        }
    }

    /// Where the user manages the account itself.
    #[must_use]
    pub fn website(self) -> &'static str {
        match self {
            Self::Proton => "https://account.proton.me/",
            Self::ICloud => "https://www.icloud.com/",
        }
    }

    /// The ways of signing in to it, the best one first.
    #[must_use]
    pub fn ways(self) -> &'static [Way] {
        match self {
            Self::Proton => &[Way::Password, Way::ServicePage],
            Self::ICloud => &[Way::Browser],
        }
    }

    /// The way of signing in whose session an app uses. `None` if the service
    /// has nothing for the app.
    #[must_use]
    pub fn way_for(self, app: App) -> Option<Way> {
        match (self, app) {
            // No app can use an iCloud account yet.
            (_, App::Accounts) | (Self::ICloud, _) => None,
            // Proton lets a session from its page into Drive only
            // (docs/apis/proton.md).
            (Self::Proton, App::Drive) => Some(Way::ServicePage),
            (Self::Proton, App::Mail | App::Calendar) => Some(Way::Password),
        }
    }

    /// The apps the user is signed in for after signing in one way. The
    /// password covers all that the service has something for: where an app
    /// uses the other session, that is made from this one.
    pub fn apps(self, way: Way) -> impl Iterator<Item = App> {
        App::USERS.iter().copied().filter(move |&app| {
            self.way_for(app)
                .is_some_and(|needed| way == Way::Password || way == needed)
        })
    }
}

/// An app that uses accounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum App {
    /// Connectivity itself: the only one that may change accounts.
    Accounts,
    /// Drive.
    Drive,
    /// Mail.
    Mail,
    /// Calendar.
    Calendar,
}

impl App {
    /// The apps that use accounts. Connectivity manages them and isn't one.
    pub const USERS: &'static [Self] = &[Self::Mail, Self::Calendar, Self::Drive];

    /// Its name, for the user.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Accounts => "Connectivity",
            Self::Drive => "Drive",
            Self::Mail => "Mail",
            Self::Calendar => "Calendar",
        }
    }

    /// What it does with an account, for the user.
    #[must_use]
    pub fn purpose(self) -> &'static str {
        match self {
            Self::Accounts => "Sign in and manage accounts",
            Self::Drive => "Files and folders",
            Self::Mail => "Read and send mail",
            Self::Calendar => "Events and calendars",
        }
    }

    /// The app's program, which is also its package.
    #[must_use]
    pub fn program(self) -> &'static str {
        match self {
            Self::Accounts => "connectivity",
            Self::Drive => "connectivity-drive",
            Self::Mail => "connectivity-mail",
            Self::Calendar => "connectivity-calendar",
        }
    }
}

/// A way of signing in. Each gives a session of its own, which a service may
/// let do different things. An account can have one or both. What they are for
/// is the service's to say ([`Service::way_for`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// On the service's own page in the browser.
    ServicePage,
    /// With the password, typed in Connectivity.
    Password,
    /// With the login the user already has in a browser.
    Browser,
}

impl Way {
    /// Both of Proton's ways.
    pub const ALL: &'static [Self] = &[Self::ServicePage, Self::Password];

    /// How the user signs in, as the end of a sentence.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::ServicePage => "on the service's own page",
            Self::Password => "with your password",
            Self::Browser => "with your browser's login",
        }
    }
}

/// The names of apps, for the user: "Mail, Calendar and Drive".
#[must_use]
pub fn names(apps: impl Iterator<Item = App>) -> String {
    let mut names: Vec<&str> = apps.map(App::name).collect();
    match (names.pop(), names.is_empty()) {
        (None, _) => String::new(),
        (Some(only), true) => only.to_owned(),
        (Some(last), false) => format!("{} and {last}", names.join(", ")),
    }
}

/// What the service says about the account's owner and size.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// The name the service shows for the user.
    #[serde(default)]
    pub display_name: String,
    /// Bytes used.
    #[serde(default)]
    pub used_space: u64,
    /// Bytes there are in all.
    #[serde(default)]
    pub max_space: u64,
}

/// An account, as the apps see it. No secrets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    /// Its ID.
    pub id: AccountId,
    /// The service.
    pub service: Service,
    /// What the user calls it ("Work"). Show this, with the address where two
    /// could be confused.
    pub name: String,
    /// Its address at the service.
    pub email: String,
    /// The profile, as last seen.
    pub profile: Profile,
    /// The ways it is signed in. A service from before an update doesn't say.
    #[serde(default)]
    pub ways: Vec<Way>,
    /// When it was signed in to (Unix seconds).
    pub signed_in_at: u64,
    /// Whether it may be used now.
    pub state: State,
    /// Calls wait until then (Unix seconds), because the service asked.
    pub waiting_until: Option<u64>,
    /// Whether it's part of views that show several accounts together.
    pub in_combined: bool,
    /// The apps that may use it.
    pub apps: Vec<App>,
    /// Whether the user is told when it stops.
    pub notify: bool,
    /// Always empty. Apps from before an update can't read an account without
    /// it: there, it held the apps that used the account for new things.
    #[serde(skip_deserializing)]
    pub default_for: [App; 0],
}

impl AccountInfo {
    /// Whether the account is signed in for `app`.
    #[must_use]
    pub fn is_signed_in_for(&self, app: App) -> bool {
        app == App::Accounts
            || self
                .ways
                .iter()
                .any(|&way| self.service.apps(way).any(|a| a == app))
    }

    /// What to call it wherever accounts are told apart: "ada@example.org
    /// (Proton)", or "Work (Proton)" once the user has named it.
    #[must_use]
    pub fn title(&self) -> String {
        format!("{} ({})", self.name, self.service.name())
    }

    /// What goes under its name: the service, and the address if the name is
    /// another one.
    #[must_use]
    pub fn subtitle(&self) -> String {
        if self.name.eq_ignore_ascii_case(&self.email) {
            self.service.name().to_owned()
        } else {
            format!("{}, {}", self.email, self.service.name())
        }
    }
}

/// A sign-in that has begun.
#[derive(Clone, Serialize, Deserialize)]
pub struct SignIn {
    /// Its ID, for asking how it goes.
    pub id: String,
    /// The page to open. It carries a key: show it only to the user.
    pub url: String,
    /// The code the page shows, to compare.
    pub code: String,
}

impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignIn")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Something secret that the user typed: a password or a code.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(transparent)]
pub struct Typed(pub String);

impl fmt::Debug for Typed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Typed")
    }
}

/// How a sign-in goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInState {
    /// The user hasn't approved it in the browser yet, or the service is asked.
    Waiting,
    /// The service wants to know that a person is there. The user answers at `url`,
    /// and then it goes on with any [`Request::AnswerSignIn`].
    HumanCheck {
        /// The service's page. Show it only to the user.
        url: String,
    },
    /// The code from the user's authenticator app is needed.
    Code {
        /// Whether one was refused.
        wrong: bool,
    },
    /// The second password is needed, which opens the account's keys.
    SecondPassword {
        /// Whether one did not fit.
        wrong: bool,
    },
    /// Done: this account was added, or signed in again.
    Done(AccountId),
    /// It did not work, and why.
    Failed(String),
}

impl SignInState {
    /// Whether it is over.
    #[must_use]
    pub fn is_over(&self) -> bool {
        matches!(self, Self::Done(_) | Self::Failed(_))
    }
}

/// What an app needs to call Proton itself. The refresh token stays in the
/// service, which alone renews the session.
#[derive(Clone, Serialize, Deserialize)]
pub struct ProtonCredentials {
    /// How the session was made.
    pub way: Way,
    /// Where Proton is.
    pub base_url: String,
    /// The session.
    pub session: Tokens,
    /// The passphrases of the account's keys.
    pub key_passphrases: KeyPassphrases,
}

impl fmt::Debug for ProtonCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProtonCredentials")
    }
}

/// The part of a session the apps get.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Tokens {
    /// Session ID.
    pub uid: String,
    /// Access token.
    pub access_token: String,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tokens")
    }
}

/// A request, with the app that makes it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ask {
    /// Who asks.
    pub app: App,
    /// For what.
    pub request: Request,
}

/// What can be asked of the service. Unless noted, only Connectivity may.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Any app: the accounts it may use, in the user's order, as `Vec<AccountInfo>`.
    List,
    /// Any app: the same now and after every change, until the app hangs up.
    Watch,
    /// Any app: [`ProtonCredentials`] of an account it may use.
    Credentials(AccountId),
    /// Any app: new [`Tokens`], because `failed` no longer works.
    Renew {
        /// The account.
        account: AccountId,
        /// The tokens that were refused.
        failed: Tokens,
    },
    /// Any app: leave to send one call. After the answer the app sends the
    /// call's outcome as an [`account_guard::Answer`] and gets an empty answer.
    Enter {
        /// The account.
        account: AccountId,
        /// What the call is.
        kind: CallKind,
        /// Its [`account_guard::call_label`].
        call: String,
    },
    /// Begins a sign-in, as [`SignIn`].
    BeginSignIn(Service),
    /// Signs in with the password. The answer is the sign-in's ID.
    SignInWithPassword {
        /// The service.
        service: Service,
        /// The account's address or name there.
        address: String,
        /// Its password.
        password: Typed,
    },
    /// What a sign-in with the password waits for: a code, the second password,
    /// or nothing after a check whether a person is there.
    AnswerSignIn {
        /// The sign-in.
        id: String,
        /// The answer.
        answer: Typed,
    },
    /// How a sign-in goes, as [`SignInState`].
    SignInState(String),
    /// Gives a sign-in up.
    CancelSignIn(String),
    /// Names an account.
    SetName {
        /// The account.
        account: AccountId,
        /// What the user calls it.
        name: String,
    },
    /// Puts the accounts in this order.
    SetOrder(Vec<AccountId>),
    /// Lets an app use an account, or not.
    SetAccess {
        /// The account.
        account: AccountId,
        /// The app.
        app: App,
        /// Whether it may.
        allowed: bool,
    },
    /// Shows an account in combined views, or not.
    SetCombined {
        /// The account.
        account: AccountId,
        /// Whether to.
        on: bool,
    },
    /// Tells the user when an account stops, or not. Any app may, for the
    /// accounts it can use.
    SetNotify {
        /// The account.
        account: AccountId,
        /// Whether to.
        on: bool,
    },
    /// Stops an account until it's resumed.
    Pause(AccountId),
    /// Sends one small call to see whether a paused account works again. The
    /// answer is an error if it doesn't.
    Resume(AccountId),
    /// What happened to an account, as `Vec<Event>`, oldest first.
    History(AccountId),
    /// Reads an account's profile again.
    Refresh(AccountId),
    /// Ends an account's session at the service and forgets it. The answer is
    /// whether the service confirmed that.
    SignOut(AccountId),
    /// The logins to a service that the user has in a browser, as
    /// `Vec<BrowserLogin>`. Browsers are only read when this is asked.
    BrowserLogins(Service),
    /// Adds the accounts of these logins, by [`BrowserLogin::id`]. The answer
    /// is their IDs. No cookie goes over the socket.
    ImportLogins(Vec<String>),
}

/// A login to a service that the user has in a browser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserLogin {
    /// Names it to [`Request::ImportLogins`], for as long as the service runs.
    pub id: String,
    /// The browser's name.
    pub browser: String,
    /// Which of the browser's profiles, if that needs saying.
    pub profile: Option<String>,
    /// The account's address, if the browser tells it.
    pub address: Option<String>,
    /// Whether it can be used.
    pub state: LoginState,
    /// Whether its account is in Connectivity already.
    pub added: bool,
}

/// Whether a browser's login can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginState {
    /// It can.
    Works,
    /// The browser is signed out of it.
    Ended,
    /// The account's settings don't allow its data on the web.
    WebAccessOff,
}

/// Why a request failed. The words are for the user.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// No such account or sign-in.
    #[error("The account is not in Connectivity any more.")]
    Gone,
    /// The app may not do this.
    #[error("This app may not do that. Connectivity decides which apps may use an account.")]
    NotAllowed,
    /// The account isn't signed in the way that this app needs.
    #[error("{} needs a sign-in {}. Open Connectivity to do that.", .0.name(), .1.text())]
    NeedsSignIn(App, Way),
    /// The account's protection said no.
    #[error("{0}")]
    Stopped(Refusal),
    /// The keyring or a file could not be used.
    #[error("The sign-ins could not be stored or read: {0}")]
    Storage(String),
    /// The service (such as Proton) or the network failed.
    #[error("{0}")]
    Service(String),
    /// The request makes no sense.
    #[error("{0}")]
    Invalid(String),
    /// The service can't be started or reached.
    #[error("Connectivity could not be started: {0}")]
    Unreachable(String),
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Self::Stopped(refusal)
    }
}

/// History events come from the guard; named here so that apps need one crate.
pub(crate) type History = Vec<Event>;

/// The longest line either side accepts.
const LONGEST: u64 = 4 * 1024 * 1024;

/// Reads one message. `None` when the other side hung up.
pub async fn read_line<T: DeserializeOwned>(
    from: &mut (impl AsyncBufRead + Unpin),
) -> std::io::Result<Option<T>> {
    use tokio::io::AsyncReadExt;
    let mut line = Zeroizing::new(Vec::new());
    let read = from.take(LONGEST).read_until(b'\n', &mut line).await?;
    if read == 0 {
        return Ok(None);
    }
    serde_json::from_slice(&line)
        .map(Some)
        .map_err(std::io::Error::other)
}

/// Writes one message.
pub async fn write_line(
    to: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> std::io::Result<()> {
    let mut line = Zeroizing::new(serde_json::to_vec(message).map_err(std::io::Error::other)?);
    line.push(b'\n');
    to.write_all(&line).await?;
    to.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_told_apart_by_its_address_and_service() {
        let mut account = AccountInfo {
            id: AccountId("1".to_owned()),
            service: Service::Proton,
            name: "ada@example.org".to_owned(),
            email: "ada@example.org".to_owned(),
            profile: Profile::default(),
            signed_in_at: 0,
            ways: Vec::new(),
            state: State::Active,
            waiting_until: None,
            in_combined: true,
            apps: Vec::new(),
            notify: true,
            default_for: [],
        };
        assert_eq!(account.title(), "ada@example.org (Proton)");
        assert_eq!(account.subtitle(), "Proton");
        account.name = "Work".to_owned();
        assert_eq!(account.title(), "Work (Proton)");
        assert_eq!(account.subtitle(), "ada@example.org, Proton");
    }

    #[test]
    fn apps_are_named_as_in_a_sentence() {
        assert_eq!(names(std::iter::empty()), "");
        let covered = |way| names(Service::Proton.apps(way));
        assert_eq!(covered(Way::ServicePage), "Drive");
        assert_eq!(covered(Way::Password), "Mail, Calendar and Drive");
    }
}
