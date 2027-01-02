//! How the apps reach the accounts the user signed in to in Connectivity.
//!
//! One background process, Connectivity's service, keeps every sign-in and lets
//! every call through ([`account_guard`]), so that several apps together stay
//! within one account's limits, and a blocked account stops everywhere at once.
//! Apps talk to it over a socket only the user can open:
//!
//! ```no_run
//! # async fn example() -> Result<(), accounts_client::Failure> {
//! let accounts = accounts_client::Accounts::connect(accounts_client::App::Drive).await?;
//! for account in accounts.list().await? {
//!     let (api, keys) = accounts.proton(&account.id).await?;
//!     // `api` asks the service before every call and gets new tokens from it.
//! }
//! # Ok(())
//! # }
//! ```
//!
//! What the socket does not do: tell apps of the same user apart. An app says
//! which one it is, and an app that lies is believed. Anything that runs as the
//! user could read the user's files anyway.

mod client;
mod paths;
mod program;
mod protocol;
mod proton;

pub use client::{Accounts, Watcher};
pub use paths::socket_path;
pub use protocol::{
    AccountId, AccountInfo, App, Ask, BrowserLogin, Failure, LoginState, Profile,
    ProtonCredentials, Request, Service, SignIn, SignInState, Tokens, Typed, Way, names, read_line,
    write_line,
};
pub use proton::proton_client;
