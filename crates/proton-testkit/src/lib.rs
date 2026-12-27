//! Tests against the real Proton, on the test account only.
//!
//! They use the Connectivity app installed on this computer, so they share its
//! sign-in, its limits and its pauses. `CONNECTIVITY_TEST_ACCOUNT` holds the
//! address of the test account. Without it, or if no account has exactly that
//! address, nothing is sent.
//!
//! Tests that call Proton are marked `#[ignore]`, so that `cargo test` never
//! does. How to run them is in `docs/testing.md`.

mod calendar;
mod made;
mod receiver;

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::Arc;

use accounts_client::{AccountInfo, Accounts, App};
use futures_util::FutureExt;
use proton_api::{ApiClient, LinkId};
use proton_auth::AccountKeys;
use proton_drive::{Drive, DriveError};

pub use calendar::{
    in_test_calendar, is_test_calendar, new_test_calendar, test_calendar, with_second_calendar,
};
pub use made::Maker;
pub use receiver::{Received, Receiver, receiver_address};

const VARIABLE: &str = "CONNECTIVITY_TEST_ACCOUNT";

/// The addresses that may get emails from the tests, as somebody agreed to.
///
/// # Panics
///
/// If `CONNECTIVITY_TEST_GUESTS` is not set.
#[must_use]
pub fn test_guests() -> Vec<String> {
    const GUESTS: &str = "CONNECTIVITY_TEST_GUESTS";
    let guests = std::env::var(GUESTS).unwrap_or_default();
    let guests = guests.split(',').map(str::trim);
    let guests: Vec<String> = guests
        .filter(|guest| !guest.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    assert!(
        !guests.is_empty(),
        "set {GUESTS} to the addresses that may get test emails"
    );
    guests
}

/// The test account, as an app sees it.
pub struct TestAccount {
    /// The accounts, as the app that asked.
    pub accounts: Accounts,
    /// The test account.
    pub info: AccountInfo,
}

impl TestAccount {
    /// Finds the test account. Sends nothing to Proton.
    ///
    /// # Panics
    ///
    /// If [the variable](crate) is not set, or no account has that address.
    pub async fn find(app: App) -> Self {
        let address = std::env::var(VARIABLE)
            .unwrap_or_else(|_| panic!("set {VARIABLE} to the address of the Proton test account"));
        let accounts = Accounts::connect(app)
            .await
            .expect("the Connectivity app is installed");
        let info = accounts
            .list()
            .await
            .expect("lists the accounts")
            .into_iter()
            .find(|account| account.email == address)
            // The other accounts are not named: they are private.
            .expect("the test account is signed in, and the app may use it");
        Self { accounts, info }
    }

    /// Finds the test account for tests of a whole app, which shows every
    /// account it may use. They don't run if that is any other account too:
    /// what is in it is private.
    ///
    /// # Panics
    ///
    /// As [`Self::find`], or if the app may use another account.
    pub async fn alone(app: App) -> Self {
        let found = Self::find(app).await;
        let listed = found.accounts.list().await.expect("lists the accounts");
        assert!(
            listed.len() == 1,
            "{0} may use other accounts too, and these tests would look into them. \
             In Connectivity, turn {0} off for all but the test account.",
            app.name()
        );
        found
    }

    /// A client for the test account, and its keys.
    ///
    /// # Panics
    ///
    /// If the account is paused or its keys don't open.
    pub async fn proton(&self) -> (Arc<ApiClient>, AccountKeys) {
        self.accounts
            .proton(&self.info.id)
            .await
            .expect("the test account can be used")
    }

    /// Opens its drive.
    ///
    /// # Panics
    ///
    /// If it doesn't open.
    pub async fn drive(&self) -> Drive {
        let (api, keys) = self.proton().await;
        Drive::open(api, &keys, "connectivity-test")
            .await
            .expect("the drive opens")
    }
}

/// Runs a test in a new folder in the test account's drive, and then deletes
/// that folder for good, also when the test fails. Everything a test makes
/// belongs in the folder, and nothing outside it is touched.
///
/// # Panics
///
/// If the test does, or if the folder can't be made or deleted.
pub async fn in_test_folder(test: impl AsyncFnOnce(&Drive, &LinkId)) {
    let drive = TestAccount::find(App::Drive).await.drive().await;
    let name = format!("Connectivity test {:08x}", rand::random::<u32>());
    let folder = drive
        .create_folder(&drive.root().link_id, &name)
        .await
        .expect("the test folder is made")
        .link_id;
    let outcome = AssertUnwindSafe(test(&drive, &folder)).catch_unwind().await;
    let deleted = delete(&drive, &folder).await;
    if let Err(panic) = outcome {
        if let Err(error) = deleted {
            eprintln!("\"{name}\" is still in the test account: {error}");
        }
        resume_unwind(panic);
    }
    if let Err(error) = deleted {
        panic!("\"{name}\" is still in the test account: {error}");
    }
}

/// Deletes one item for good.
async fn delete(drive: &Drive, id: &LinkId) -> Result<(), DriveError> {
    let one = std::slice::from_ref(id);
    for result in drive.trash(one).await? {
        result.result?;
    }
    for result in drive.delete_from_trash(one).await? {
        result.result?;
    }
    Ok(())
}
